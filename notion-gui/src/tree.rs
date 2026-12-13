//! Page tree model + tri-state selection — ported from Python `build_tree`.
//!
//! The tree holds metadata only (id/title/parent plus a short content
//! snippet for untitled pages); full content is never stored here, keeping
//! memory flat even for large workspaces.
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
    /// Short content snippet for untitled pages (set at load time); None
    /// keeps the id-based fallback label. Raw `title` stays empty for
    /// untitled pages so the export worker still recognises them.
    pub preview: Option<String>,
    pub parent: Option<usize>,
    pub children: Vec<usize>,
    pub depth: usize,
}

impl Node {
    /// What the tree shows: the raw title, else a content snippet, else the
    /// stable id-based fallback for untitled pages.
    pub fn display_title(&self) -> String {
        if !self.title.is_empty() {
            return self.title.clone();
        }
        match &self.preview {
            Some(p) => p.clone(),
            None => crate::untitled::fallback(&self.id),
        }
    }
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
                preview: None,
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

    /// Nodes shown while filtering: title/preview matches plus all their
    /// ancestors, so the hierarchy context survives.
    fn show_mask(&self, filter: &str) -> Vec<bool> {
        let f = filter.to_lowercase();
        let mut show = vec![false; self.nodes.len()];
        for (i, node) in self.nodes.iter().enumerate() {
            let hit = node.title.to_lowercase().contains(&f)
                || node
                    .preview
                    .as_deref()
                    .is_some_and(|p| p.to_lowercase().contains(&f));
            if hit {
                show[i] = true;
                let mut up = node.parent;
                while let Some(p) = up {
                    show[p] = true;
                    up = self.nodes[p].parent;
                }
            }
        }
        show
    }

    /// Indices visible under a case-insensitive title filter: matches plus
    /// all their ancestors (hierarchy preserved). Untitled pages also match
    /// on their preview snippet. Empty filter = everything.
    pub fn visible(&self, filter: &str) -> Vec<usize> {
        if filter.trim().is_empty() {
            return self.preorder();
        }
        let show = self.show_mask(filter);
        self.preorder().into_iter().filter(|i| show[*i]).collect()
    }

    /// Exact render order: the node rows to draw, top to bottom. Without a
    /// filter, collapsed subtrees are cut off; while filtering, only matches
    /// and their ancestors are drawn (collapsed ancestors never hide a
    /// match). Every node appears at most once — an earlier flat loop over
    /// `visible()` combined with recursive rendering drew each node once per
    /// visible ancestor (duplicate rows, phantom children).
    pub fn render_order(&self, filter: &str) -> Vec<usize> {
        let filtering = !filter.trim().is_empty();
        let show = if filtering { self.show_mask(filter) } else { Vec::new() };
        let mut out = Vec::new();
        for &r in &self.roots {
            if !filtering || show[r] {
                self.walk_render(r, filtering, &show, &mut out);
            }
        }
        out
    }

    fn walk_render(&self, i: usize, filtering: bool, show: &[bool], out: &mut Vec<usize>) {
        out.push(i);
        for &c in &self.nodes[i].children {
            let draw = if filtering { show[c] } else { self.expanded[i] };
            if draw {
                self.walk_render(c, filtering, show, out);
            }
        }
    }

    /// Store the content snippet of an untitled page (load-time preview).
    pub fn set_preview(&mut self, node: usize, preview: Option<String>) {
        self.nodes[node].preview = preview;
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
                // Empty title = untitled page; export.rs names it from the
                // content (snippet, fallback id, or skip when blank).
                title: node.title.clone(),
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
    fn render_order_draws_each_node_once_and_respects_collapse() {
        let mut t = fixture(); // A(root,expanded) -> B ; C(root,expanded) -> D -> E
        let a = t.index[&norm_id("a1")];
        let b = t.index[&norm_id("b2")];
        let c = t.index[&norm_id("c3")];
        let d = t.index[&norm_id("d4")];
        let e = t.index[&norm_id("e5")];
        // Roots start expanded; D collapsed -> E hidden, no duplicates.
        assert_eq!(t.render_order(""), vec![a, b, c, d]);
        // Collapsing root A cuts its subtree (the root row itself stays).
        t.expanded[a] = false;
        assert_eq!(t.render_order(""), vec![a, c, d]);
        // Expanding D reveals E exactly once.
        t.expanded[a] = true;
        t.expanded[d] = true;
        assert_eq!(t.render_order(""), vec![a, b, c, d, e]);
    }

    #[test]
    fn render_order_filter_shows_matches_and_ancestors_only() {
        let t = fixture();
        let a = t.index[&norm_id("a1")];
        let c = t.index[&norm_id("c3")];
        let d = t.index[&norm_id("d4")];
        let e = t.index[&norm_id("e5")];
        // Filter "E": ancestors C, D + match E; sibling branch A->B hidden.
        // Collapsed state is ignored while filtering so E is never hidden.
        assert_eq!(t.render_order("E"), vec![c, d, e]);
        assert!(!t.render_order("E").contains(&a));
        // No match -> nothing drawn.
        assert!(t.render_order("zzz").is_empty());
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
    fn display_title_falls_back_for_untitled_pages() {
        let pages = vec![page("abc123456789", "", None), page("t1", "Real", None)];
        let mut t = TreeModel::build(&pages);
        let u = t.index[&norm_id("abc123456789")];
        let r = t.index[&norm_id("t1")];
        assert_eq!(t.nodes[u].display_title(), "untitled-abc12345");
        assert_eq!(t.nodes[r].display_title(), "Real");
        t.set_preview(u, Some("Some content words".into()));
        assert_eq!(t.nodes[u].display_title(), "Some content words");
    }

    #[test]
    fn filter_matches_untitled_preview_text() {
        let pages = vec![page("u1", "", None), page("k1", "Keep", None)];
        let mut t = TreeModel::build(&pages);
        let u = t.index[&norm_id("u1")];
        t.set_preview(u, Some("quarterly planning notes".into()));
        let vis = t.visible("planning");
        assert_eq!(vis.len(), 1);
        assert_eq!(vis[0], u, "preview text must find the untitled page");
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