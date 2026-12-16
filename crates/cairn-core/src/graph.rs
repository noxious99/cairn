//! The note graph: notes, the tags/sites/repos they share, and [[links]] between them.
//! Storage-independent, so the SQLite index and the Postgres hub build the same graph.

use std::collections::{HashMap, HashSet};

use serde::Serialize;

use crate::note::{Kind, Status};

/// What the graph needs to know about one note.
#[derive(Debug, Clone)]
pub struct GraphInput {
    pub id: String,
    pub title: String,
    pub kind: Kind,
    pub status: Status,
    pub priority: u8,
    pub domain: Option<String>,
    pub repo: Option<String>,
    pub tags: Vec<String>,
    /// Lowercased [[link]] targets.
    pub links: Vec<String>,
}

/// A node in the note graph: a note, or something notes connect through.
#[derive(Debug, Clone, Serialize)]
pub struct GraphNode {
    pub id: String,
    pub label: String,
    /// `note`, `tag`, `site`, `repo`, or `missing` (a [[link]] to a note that doesn't exist yet)
    pub kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note_kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<Status>,
    pub priority: u8,
    /// Number of edges touching this node.
    pub degree: u32,
}

#[derive(Debug, Clone, Serialize)]
pub struct GraphEdge {
    pub source: String,
    pub target: String,
    /// `link`, `tag`, `site` or `repo`
    pub kind: &'static str,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Graph {
    pub nodes: Vec<GraphNode>,
    pub edges: Vec<GraphEdge>,
}

fn hub_node(id: &str, label: &str, kind: &'static str) -> GraphNode {
    GraphNode {
        id: id.to_string(),
        label: label.to_string(),
        kind,
        note_kind: None,
        status: None,
        priority: 0,
        degree: 0,
    }
}

/// Build the graph. Pass notes oldest first: when two notes share a title,
/// links go to the older one.
pub fn build(notes: Vec<GraphInput>) -> Graph {
    let mut by_title: HashMap<String, String> = HashMap::new();
    for n in &notes {
        by_title
            .entry(n.title.to_lowercase())
            .or_insert_with(|| n.id.clone());
    }
    let ids: HashSet<&str> = notes.iter().map(|n| n.id.as_str()).collect();

    let mut hubs: HashMap<String, GraphNode> = HashMap::new();
    let mut edges = Vec::new();
    // Edge from a note to a shared node (tag, site, repo, missing note), creating it if needed.
    let mut connect = |source: &str, hub: String, label: &str, kind: &'static str| {
        hubs.entry(hub.clone())
            .or_insert_with(|| hub_node(&hub, label, kind));
        let edge_kind = if kind == "missing" { "link" } else { kind };
        (source.to_string(), hub, edge_kind)
    };

    for n in &notes {
        let mut out = Vec::new();
        if let Some(d) = &n.domain {
            out.push(connect(&n.id, format!("site:{d}"), d, "site"));
        }
        if let Some(repo) = &n.repo {
            let name = repo.rsplit(['/', '\\']).next().unwrap_or(repo);
            out.push(connect(&n.id, format!("repo:{name}"), name, "repo"));
        }
        for t in &n.tags {
            out.push(connect(&n.id, format!("tag:{t}"), &format!("#{t}"), "tag"));
        }
        for target in &n.links {
            match by_title.get(target) {
                Some(dest) if dest != &n.id && ids.contains(dest.as_str()) => {
                    out.push((n.id.clone(), dest.clone(), "link"));
                }
                Some(_) => {}
                None => out.push(connect(
                    &n.id,
                    format!("missing:{target}"),
                    target,
                    "missing",
                )),
            }
        }
        edges.extend(out.into_iter().map(|(source, target, kind)| GraphEdge {
            source,
            target,
            kind,
        }));
    }

    let mut nodes: Vec<GraphNode> = notes
        .into_iter()
        .map(|n| GraphNode {
            id: n.id,
            label: n.title,
            kind: "note",
            note_kind: Some(n.kind),
            status: Some(n.status),
            priority: n.priority,
            degree: 0,
        })
        .collect();
    let mut hub_nodes: Vec<GraphNode> = hubs.into_values().collect();
    hub_nodes.sort_by(|a, b| a.id.cmp(&b.id));
    nodes.extend(hub_nodes);

    let mut degree: HashMap<&str, u32> = HashMap::new();
    for e in &edges {
        *degree.entry(e.source.as_str()).or_default() += 1;
        *degree.entry(e.target.as_str()).or_default() += 1;
    }
    let degrees: Vec<u32> = nodes
        .iter()
        .map(|n| degree.get(n.id.as_str()).copied().unwrap_or(0))
        .collect();
    for (node, d) in nodes.iter_mut().zip(degrees) {
        node.degree = d;
    }
    Graph { nodes, edges }
}
