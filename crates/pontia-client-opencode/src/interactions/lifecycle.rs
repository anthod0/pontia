use super::{
    FormInfo, NativeInteraction, NativeKind, PermissionRequest, observe_form, observe_permission,
};
use crate::{api, shared::Shared};
use pontia_agent_control::EventIngestService;
use pontia_core::Result;
use std::{collections::HashSet, sync::Arc};

pub async fn settle_permission(shared: &Arc<Shared>, native: &str, request: &str) -> Result<()> {
    settle_matching(shared, |item| {
        item.native_session == native
            && matches!(&item.kind, NativeKind::Permission { request_id } if request_id == request)
    })
    .await
}

pub async fn settle_form(shared: &Arc<Shared>, native: &str, form: &str) -> Result<()> {
    settle_matching(shared, |item| {
        item.native_session == native
            && matches!(&item.kind, NativeKind::Form { form_id, .. } if form_id == form)
    })
    .await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .remove(&(native.to_owned(), form.to_owned()));
    Ok(())
}

async fn settle_matching(
    shared: &Arc<Shared>,
    matches: impl Fn(&NativeInteraction) -> bool,
) -> Result<()> {
    let items = shared
        .interactions
        .lock()
        .await
        .associations
        .iter()
        .filter(|(_, item)| matches(item))
        .map(|(id, item)| (id.clone(), item.clone()))
        .collect::<Vec<_>>();
    if items.is_empty() {
        return Ok(());
    }
    let service = shared.interaction_service()?;
    for (id, native) in items {
        service
            .settle(
                &native.session,
                &native.report_key,
                &native.digest,
                &format!("{}:native-settled", native.report_key),
                if native.deliverable {
                    "expired"
                } else {
                    "delivered"
                },
            )
            .await?;
        shared.interactions.lock().await.associations.remove(&id);
    }
    Ok(())
}

pub async fn expire_session(shared: &Arc<Shared>, native: &str) -> Result<()> {
    settle_matching(shared, |item| item.native_session == native).await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .retain(|(owner, _), _| owner != native);
    Ok(())
}

pub async fn expire_pontia_session(shared: &Arc<Shared>, session: &str) -> Result<()> {
    settle_matching(shared, |item| item.session == session).await?;
    shared
        .interactions
        .lock()
        .await
        .forms
        .retain(|_, form| form.session != session);
    Ok(())
}

pub async fn await_reconnect(shared: &Arc<Shared>) {
    let Ok(service) = shared.interaction_service() else {
        return;
    };
    let pending = shared
        .interactions
        .lock()
        .await
        .associations
        .iter()
        .filter(|(_, item)| item.deliverable)
        .map(|(id, item)| (item.session.clone(), id.clone()))
        .collect();
    service.await_reconnect(pending).await;
}

pub async fn reconcile(
    events: &EventIngestService,
    shared: &Arc<Shared>,
    client: &api::Client,
) -> Result<()> {
    let mut directories = HashSet::new();
    for item in events
        .store()
        .queries()
        .list_active_shutdown_sessions("opencode")
        .await?
    {
        if let Some(binding) = events
            .store()
            .bindings()
            .binding_for_session(&item.session_id)
            .await?
        {
            directories.insert(binding.launch_cwd);
        }
    }
    let mut seen_permissions = HashSet::new();
    let mut seen_forms = HashSet::new();
    for directory in directories {
        for value in client.permission_requests(&directory).await? {
            let request: PermissionRequest = serde_json::from_value(value.clone())?;
            seen_permissions.insert((request.session_id.clone(), request.id.clone()));
            observe_permission(events, shared, client, value).await?;
        }
        for value in client.forms(&directory).await? {
            let form: FormInfo = serde_json::from_value(value.clone())?;
            seen_forms.insert((form.session_id.clone(), form.id.clone()));
            observe_form(events, shared, client, value).await?;
        }
    }
    let missing = {
        let state = shared.interactions.lock().await;
        state
            .associations
            .values()
            .filter(|item| match &item.kind {
                NativeKind::Permission { request_id } => {
                    !seen_permissions.contains(&(item.native_session.clone(), request_id.clone()))
                }
                NativeKind::Form { form_id, .. } => {
                    !seen_forms.contains(&(item.native_session.clone(), form_id.clone()))
                }
            })
            .map(|item| match &item.kind {
                NativeKind::Permission { request_id } => {
                    (item.native_session.clone(), request_id.clone(), true)
                }
                NativeKind::Form { form_id, .. } => {
                    (item.native_session.clone(), form_id.clone(), false)
                }
            })
            .collect::<HashSet<_>>()
    };
    for (native, id, permission) in missing {
        if permission {
            settle_permission(shared, &native, &id).await?;
        } else {
            settle_form(shared, &native, &id).await?;
        }
    }
    Ok(())
}
