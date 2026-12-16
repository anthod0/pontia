# GitHub triggers

Connect a GitHub App in Dashboard under **Triggers → New trigger → GitHub**. Install it on the repositories you want to monitor. Pontia stores the App private key and webhook secret on this device. Disconnecting the App removes both credentials from the device.

When you create or edit a trigger, choosing an App refreshes its authorized repositories and subscribed events. Use **Refresh** after changing permissions on GitHub. Selecting a preset or event in Pontia only filters incoming deliveries. To receive additional events, subscribe to them in GitHub App settings first.

If GitHub is unreachable, select a saved repository or enter `owner/repo` manually. Separate multiple names with commas. Leaving the field blank matches all repositories accessible to the App.

Local administrators can run `pontia trigger github apps` to find the App record ID and `pontia trigger github refresh <app_id>` to refresh its permissions.
