//! Page tree model + tri-state selection — ported from Python `build_tree`.
//!
//! The tree holds metadata only (id/title/parent); content is never stored
//! here, keeping memory flat even for large workspaces.
//!
//! Selection model: each node has an `own` flag (is the page itself selected).
//! The displayed tri-state is derived:
//! - `Selected`   — own + all descendants selected
//! - `Unselected` — not own + no descendant selected
//! - `Partial`    — anything else (own but some descendant off, or vice versa)

use std::collections::{HashMap, VecDeque};

use crate::notion_api::{norm_id, NotionPage};

#[derive(Debug, Clone)]
pub struct Node {
    pub id: String,
    pub title: String,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub depth: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    Unselected,
    Partial,
    Selected,
}

/// A selected page and its selected descendants, ready for the export worker.
#[derive(Debug, Clone)]
pub struct ExportPage {
    pub id: String,
    pub title: String,
    pub children: Vec<ExportPage>,
}

#[derive(Debug, Default)]
pub struct TreeModel {
    pub nodes: Vec<Node>,
    pub roots: Vec<usize>,
    pub states: Vec<NodeState>,
    /// Is the page itself selected (independent of descendants)?
    own: Vec<bool>,
    pub expanded: Vec<bool>,
    /// Number of descendants (excluding the node itself).
    pub counts: Vec<usize>,
    index: HashMap<String, usize>,
}

impl TreeModel {
    /// Build from a flat search result; pages whose parent is outside the set
    /// (or a database/workspace) become roots. Database rows are skipped by
    /// the caller and counted there.
    pub fn build(pages: &[NotionPage]) -> Self {
        let mut model = Self::default();
        for p in pages {
            model.index.insert(norm_id(&p.id), model.nodes.len());
            model.nodes.push(Node {
                id: p.id.clone(),
                title: p.title.clone(),
                parent: None,
                children: Vec::new(),
                depth: 0,
            });
            model.states.push(NodeState::Unselected);
            model.own.push(false);
            model.expanded.push(false);
            model.counts.push(0);
        }
        for (i, p) in pages.iter().enumerate() {
            if let Some(pid) = &p.parent_page_id {
                if let Some(&parent) = model.index.get(&norm_id(pid)) {
                    model.nodes[i].parent = Some(parent);
                    model.nodes[parent].children.push(i);
                }
            }
        }
        // Children and roots sorted by raw title — exact Python parity
        // (`sorted(kids/roots, key=page_title)` in notion-export.py).
        let titles: Vec<String> = model.nodes.iter().map(|n| n.title.clone()).collect();
        for node in &mut model.nodes {
            node.children.sort_by(|a, b| titles[*a].cmp(&titles[*b]));
        }
        model.roots = (0..model.nodes.len())
            .filter(|i| model.nodes[*i].parent.is_none())
            .collect();
        model.roots.sort_by(|a, b| titles[*a].cmp(&titles[*b]));
        // Depth top-down from roots (search order says nothing about depth).
        let mut queue: VecDeque<usize> = model.roots.clone().into();
        while let Some(i) = queue.pop_front() {
            let depth = model.nodes[i]
                .parent
                .map(|p| model.nodes[p].depth + 1)
                .unwrap_or(0);
            model.nodes[i].depth = depth;
            queue.extend(model.nodes[i].children.iter().copied());
        }
        // Descendant counts bottom-up (reverse preorder = children first).
        let mut order = model.preorder();
        order.reverse();
        for i in order {
            let mut count = 0;
            for &c in &model.nodes[i].children {
                count += 1 + model.counts[c];
            }
            model.counts[i] = count;
        }
        // Roots start expanded so the first screen shows the top level.
        for r in &model.roots {
            model.expanded[*r] = true;
        }
        model
    }

    /// Look up a node by Notion page id (dashes/case insensitive).
    pub fn find(&self, id: &str) -> Option<usize> {
        self.index.get(&norm_id(id)).copied()
    }

    /// Preorder traversal (roots in order, then children) — render order.
    pub fn preorder(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(self.nodes.len());
        let mut stack: Vec<usize> = self.roots.iter().rev().copied().collect();
        while let Some(i) = stack.pop() {
            out.push(i);
            for &c in self.nodes[i].children.iter().rev() {
                stack.push(c);
            }
        }
        out
    }

    /// Indices visible under a case-insensitive title filter: matches plus
    /// all their ancestors (hierarchy preserved). Empty filter = everything.
    pub fn visible(&self, filter: &str) -> Vec<usize> {
        if filter.trim().is_empty() {
            return self.preorder();
        }
        let f = filter.to_lowercase();
        let mut show = vec![false; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            if node.title.to_lowercase().contains(&f) {
                show[i] = true;
                let mut up = node.parent;
                while let Some(p) = up {
                    show[p] = true;
                    up = self.nodes[p].parent;
                }
            }
        }
        self.preorder().into_iter().filter(|i| show[*i]).collect()
    }

    /// Recompute every tri-state from the `own` flags (children first).
    fn recompute_states(&mut self) {
        let mut order = self.preorder();
        order.reverse();
        for i in order {
            let children: Vec<NodeState> =
                self.nodes[i].children.iter().map(|c| self.states[*c]).collect();
            let all_sel = children.iter().all(|s| *s == NodeState::Selected);
            let all_unsel = children.iter().all(|s| *s == NodeState::Unselected);
            self.states[i] = if self.own[i] && all_sel {
                NodeState::Selected
            } else if !self.own[i] && all_unsel {
                NodeState::Unselected
            } else {
                NodeState::Partial
            };
        }
    }

    /// Select/deselect a node and its whole subtree.
    pub fn set_subtree(&mut self, node: usize, selected: bool) {
        let mut stack = vec![node];
        while let Some(i) = stack.pop() {
            self.own[i] = selected;
            stack.extend(self.nodes[i].children.iter().copied());
        }
        self.recompute_states();
    }

    /// Click behaviour: Selected -> deselect all; otherwise select all.
    pub fn toggle(&mut self, node: usize) {
        let selected = self.states[node] != NodeState::Selected;
        self.set_subtree(node, selected);
    }

    pub fn select_all(&mut self) {
        self.own.iter_mut().for_each(|b| *b = true);
        self.recompute_states();
    }

    pub fn clear_all(&mut self) {
        self.own.iter_mut().for_each(|b| *b = false);
        self.states.iter_mut().for_each(|s| *s = NodeState::Unselected);
    }

    /// Number of pages that will actually be exported (own flags).
    pub fn selected_count(&self) -> usize {
        self.own.iter().filter(|b| **b).count()
    }

    /// Build the export forest: pages whose own flag is set and whose ancestor
    /// chain contains no selected page become output roots; hierarchy among
    /// selected pages is preserved. Unselected pages in the middle are passed
    /// through (their selected descendants are kept, flattened into the same
    /// folder) so a selected page is never silently dropped. Result follows
    /// tree (preorder) order.
    pub fn export_selection(&self) -> Vec<ExportPage> {
        fn build(model: &TreeModel, i: usize) -> ExportPage {
            let node = &model.nodes[i];
            ExportPage {
                id: node.id.clone(),
                title: if node.title.is_empty() {
                    format!("untitled-{}", node.id.chars().take(8).collect::<String>())
                } else {
                    node.title.clone()
                },
                children: descendants(model, i),
            }
        }
        /// Selected descendants of `i`, recursing through unselected pages.
        fn descendants(model: &TreeModel, i: usize) -> Vec<ExportPage> {
            let mut out = Vec::new();
            for &c in &model.nodes[i].children {
                if model.own[c] {
                    out.push(build(model, c));
                } else {
                    out.extend(descendants(model, c));
                }
            }
            out
        }
        fn has_selected_ancestor(model: &TreeModel, i: usize) -> bool {
            let mut up = model.nodes[i].parent;
            while let Some(p) = up {
                if model.own[p] {
                    return true;
                }
                up = model.nodes[p].parent;
            }
            false
        }
        self.preorder()
            .into_iter()
            .filter(|i| self.own[*i] && !has_selected_ancestor(self, *i))
            .map(|i| build(self, i))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: &str, title: &str, parent: Option<&str>) -> NotionPage {
        NotionPage {
            id: id.into(),
            title: title.into(),
            parent_page_id: parent.map(Into::into),
            is_db_row: false,
        }
    }

    fn fixture() -> TreeModel {
        // A(root) -> B, C(root) -> D -> E
        let pages = vec![
            page("a1", "A", None),
            page("b2", "B", Some("a1")),
            page("c3", "C", None),
            page("d4", "D", Some("c3")),
            page("e5", "E", Some("d4")),
        ];
        TreeModel::build(&pages)
    }

    #[test]
    fn roots_and_hierarchy() {
        let t = fixture();
        assert_eq!(t.roots.len(), 2);
        let a = t.index[&norm_id("a1")];
        assert_eq!(t.nodes[a].children.len(), 1); // only B
        assert_eq!(t.counts[a], 1);
        let c = t.index[&norm_id("c3")];
        assert_eq!(t.counts[c], 2); // D + E
        assert_eq!(t.nodes[t.index[&norm_id("e5")]].depth, 2);
    }

    #[test]
    fn select_parent_selects_subtree_and_partial_ancestors() {
        let mut t = fixture();
        let c = t.index[&norm_id("c3")];
        t.set_subtree(c, true);
        assert_eq!(t.selected_count(), 3); // C, D, E
        let d = t.index[&norm_id("d4")];
        let e = t.index[&norm_id("e5")];
        t.set_subtree(e, false); // deselect one leaf
        assert_eq!(t.states[c], NodeState::Partial);
        assert_eq!(t.states[d], NodeState::Partial);
        assert_eq!(t.selected_count(), 2); // C, D still exported
        t.set_subtree(e, true);
        assert_eq!(t.states[c], NodeState::Selected);
        assert_eq!(t.selected_count(), 3);
    }

    #[test]
    fn toggle_flips_subtree() {
        let mut t = fixture();
        let a = t.index[&norm_id("a1")];
        t.toggle(a);
        assert_eq!(t.selected_count(), 2); // A + B
        t.toggle(a);
        assert_eq!(t.selected_count(), 0);
    }

    #[test]
    fn export_selection_keeps_hierarchy_and_promotes_orphans() {
        let mut t = fixture();
        // Select E only -> E becomes an output root (parent chain unselected).
        let e = t.index[&norm_id("e5")];
        t.set_subtree(e, true);
        let sel = t.export_selection();
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].title, "E");
        // Select A -> A with child B nested.
        let mut t2 = fixture();
        let a = t2.index[&norm_id("a1")];
        t2.set_subtree(a, true);
        let sel = t2.export_selection();
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].title, "A");
        assert_eq!(sel[0].children.len(), 1);
        assert_eq!(sel[0].children[0].title, "B");
        // Select C then deselect E -> C and D export, E does not.
        let mut t3 = fixture();
        let c = t3.index[&norm_id("c3")];
        let e3 = t3.index[&norm_id("e5")];
        t3.set_subtree(c, true);
        t3.set_subtree(e3, false);
        let sel = t3.export_selection();
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].title, "C");
        assert_eq!(sel[0].children.len(), 1);
        assert_eq!(sel[0].children[0].title, "D");
    }

    #[test]
    fn selected_page_under_unselected_parent_is_not_dropped() {
        // A(root) -> B -> C. Select all, deselect B, re-select C.
        // C must still export (passed through unselected B).
        let pages = vec![
            page("a1", "A", None),
            page("b2", "B", Some("a1")),
            page("c3", "C", Some("b2")),
        ];
        let mut t = TreeModel::build(&pages);
        let a = t.index[&norm_id("a1")];
        let b = t.index[&norm_id("b2")];
        let c = t.index[&norm_id("c3")];
        t.set_subtree(a, true); // A, B, C all selected
        t.set_subtree(b, false); // B, C deselected
        t.set_subtree(c, true); // C re-selected
        assert_eq!(t.selected_count(), 2); // A + C
        let sel = t.export_selection();
        assert_eq!(sel.len(), 1); // A is the only root
        assert_eq!(sel[0].title, "A");
        assert_eq!(sel[0].children.len(), 1); // C passed through B
        assert_eq!(sel[0].children[0].title, "C");
    }

    #[test]
    fn filter_keeps_ancestors_of_matches() {
        let t = fixture();
        let vis = t.visible("d");
        // C (ancestor) + D match; E title "e" does not contain "d".
        assert!(vis.contains(&t.index[&norm_id("c3")]));
        assert!(vis.contains(&t.index[&norm_id("d4")]));
        assert!(!vis.contains(&t.index[&norm_id("e5")]));
        assert_eq!(t.visible("").len(), 5);
    }

    #[test]
    fn big_tree_builds_fast() {
        // 1000-node chain: build + full selection must stay quick.
        let pages: Vec<NotionPage> = (0..1000)
            .map(|i| {
                let parent = if i == 0 { None } else { Some(format!("id{:04}", i - 1)) };
                page(&format!("id{i:04}"), &format!("Page {i}"), parent.as_deref())
            })
            .collect();
        let start = std::time::Instant::now();
        let mut t = TreeModel::build(&pages);
        t.select_all();
        let elapsed = start.elapsed();
        assert!(elapsed.as_millis() < 500, "took {elapsed:?}");
        assert_eq!(t.selected_count(), 1000);
    }
}