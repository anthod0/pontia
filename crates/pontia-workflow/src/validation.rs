use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::{Component, Path},
};

use crate::{Error, Result, RunWorkflowRequest, WorkflowNodeDefinition};

pub(crate) fn validate_run_request(request: &RunWorkflowRequest) -> Result<()> {
    validate_workflow_id(&request.workflow_id)?;
    if request.title.trim().is_empty() {
        return Err(Error::InvalidDefinition(
            "title must not be empty".to_string(),
        ));
    }
    validate_node_definitions(&request.nodes)
}

pub(crate) fn validate_node_definitions(nodes: &[WorkflowNodeDefinition]) -> Result<()> {
    if nodes.is_empty() {
        return Err(Error::InvalidDefinition(
            "at least one Agent Node is required".to_string(),
        ));
    }

    let mut node_indexes = HashMap::with_capacity(nodes.len());
    for (index, node) in nodes.iter().enumerate() {
        let id = node.id.trim();
        validate_node_id(id)?;
        if node_indexes.insert(id, index).is_some() {
            return Err(Error::InvalidDefinition(format!(
                "Agent Node id {id} is duplicated"
            )));
        }
        if node.title.trim().is_empty() {
            return Err(Error::InvalidDefinition(
                "Agent Node title must not be empty".to_string(),
            ));
        }
        let phase = node.phase.trim();
        if phase.is_empty() {
            return Err(Error::InvalidDefinition(
                "Agent Node phase must not be empty".to_string(),
            ));
        }
        if phase.chars().count() > 80 {
            return Err(Error::InvalidDefinition(
                "Agent Node phase must be at most 80 characters".to_string(),
            ));
        }
        if node.execution_profile_id.trim().is_empty() {
            return Err(Error::InvalidDefinition(format!(
                "Agent Node {} requires an Agent Profile",
                node.title
            )));
        }
    }
    validate_dependencies(nodes, &node_indexes)
}

pub(crate) fn validate_node_id(id: &str) -> Result<()> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    {
        return Err(Error::InvalidDefinition(format!(
            "Agent Node id {id:?} must contain 1 to 64 ASCII letters, digits, underscores, or hyphens"
        )));
    }
    Ok(())
}

fn validate_dependencies(
    nodes: &[WorkflowNodeDefinition],
    node_indexes: &HashMap<&str, usize>,
) -> Result<()> {
    let mut indegrees = vec![0usize; nodes.len()];
    let mut downstream = vec![Vec::new(); nodes.len()];
    for (index, node) in nodes.iter().enumerate() {
        let mut dependencies = HashSet::with_capacity(node.depends_on.len());
        for dependency in &node.depends_on {
            let dependency = dependency.trim();
            if dependency.is_empty() {
                return Err(Error::InvalidDefinition(format!(
                    "Agent Node {} has an empty dependency",
                    node.id
                )));
            }
            let Some(&dependency_index) = node_indexes.get(dependency) else {
                return Err(Error::InvalidDefinition(format!(
                    "Agent Node {} depends on unknown node {dependency}",
                    node.id
                )));
            };
            if dependency == node.id.trim() {
                return Err(Error::InvalidDefinition(format!(
                    "Agent Node {} cannot depend on itself",
                    node.id
                )));
            }
            if !dependencies.insert(dependency) {
                return Err(Error::InvalidDefinition(format!(
                    "Agent Node {} repeats dependency {dependency}",
                    node.id
                )));
            }
            indegrees[index] += 1;
            downstream[dependency_index].push(index);
        }
    }

    let mut queue = indegrees
        .iter()
        .enumerate()
        .filter_map(|(index, &degree)| (degree == 0).then_some(index))
        .collect::<VecDeque<_>>();
    let mut visited = 0;
    while let Some(index) = queue.pop_front() {
        visited += 1;
        for &child in &downstream[index] {
            indegrees[child] -= 1;
            if indegrees[child] == 0 {
                queue.push_back(child);
            }
        }
    }
    if visited != nodes.len() {
        let cycle = indegrees
            .iter()
            .enumerate()
            .filter_map(|(index, &degree)| {
                (degree > 0 && reaches(index, index, &downstream, &mut HashSet::new()))
                    .then_some(nodes[index].id.as_str())
            })
            .collect::<Vec<_>>()
            .join(", ");
        return Err(Error::InvalidDefinition(format!(
            "Workflow contains a dependency cycle involving: {cycle}"
        )));
    }
    Ok(())
}

fn reaches(
    start: usize,
    current: usize,
    downstream: &[Vec<usize>],
    visited: &mut HashSet<usize>,
) -> bool {
    downstream[current].iter().any(|&next| {
        next == start || (visited.insert(next) && reaches(start, next, downstream, visited))
    })
}

fn validate_workflow_id(workflow_id: &str) -> Result<()> {
    let mut components = Path::new(workflow_id).components();
    if matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && workflow_id.starts_with("wf_")
    {
        return Ok(());
    }
    Err(Error::InvalidWorkflowId(workflow_id.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WorkflowNodeDefinition;

    fn request(nodes: Vec<WorkflowNodeDefinition>) -> RunWorkflowRequest {
        RunWorkflowRequest {
            target: None,
            session_id: "origin".into(),
            runtime_id: None,
            workflow_id: "wf_validation".into(),
            title: "Validation".into(),
            cwd: "/workspace".into(),
            nodes,
        }
    }

    fn node(id: &str, depends_on: &[&str]) -> WorkflowNodeDefinition {
        WorkflowNodeDefinition {
            id: id.into(),
            phase: "Build".into(),
            title: id.into(),
            instructions: "Do the work".into(),
            execution_profile_id: "writer".into(),
            depends_on: depends_on.iter().map(|id| (*id).into()).collect(),
        }
    }

    #[test]
    fn accepts_forward_references_in_an_acyclic_graph() {
        validate_run_request(&request(vec![node("end", &["start"]), node("start", &[])])).unwrap();
    }

    #[test]
    fn rejects_duplicate_ids() {
        let error =
            validate_run_request(&request(vec![node("same", &[]), node("same", &[])])).unwrap_err();
        assert!(
            matches!(error, Error::InvalidDefinition(message) if message.contains("duplicated"))
        );
    }

    #[test]
    fn rejects_unknown_duplicate_and_self_dependencies() {
        for (nodes, expected) in [
            (vec![node("a", &["missing"])], "unknown"),
            (vec![node("a", &[]), node("b", &["a", "a"])], "repeats"),
            (vec![node("a", &["a"])], "itself"),
        ] {
            let error = validate_run_request(&request(nodes)).unwrap_err();
            assert!(
                matches!(error, Error::InvalidDefinition(message) if message.contains(expected))
            );
        }
    }

    #[test]
    fn rejects_cycles_and_names_the_involved_nodes() {
        let error =
            validate_run_request(&request(vec![node("a", &["b"]), node("b", &["a"])])).unwrap_err();
        assert!(
            matches!(error, Error::InvalidDefinition(message) if message.contains("a") && message.contains("b"))
        );
    }

    #[test]
    fn cycle_error_excludes_acyclic_descendants() {
        let error = validate_run_request(&request(vec![
            node("alpha", &["bravo"]),
            node("bravo", &["alpha"]),
            node("child", &["alpha"]),
        ]))
        .unwrap_err();
        assert!(
            matches!(error, Error::InvalidDefinition(message) if message.contains("alpha") && message.contains("bravo") && !message.contains("child"))
        );
    }
}
