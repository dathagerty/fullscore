//! Lets VoiceOver on iOS reach what is in an open menu.
//!
//! egui tells accessibility tools that a menu is inside the button that opened it. On iOS nothing can
//! be inside a button, so its menu would not be there at all.

use eframe::egui::accesskit::{Action, Node, NodeId, Role, TreeUpdate};
use eframe::egui::{Context, FullOutput, Plugin};
use std::collections::HashMap;

pub struct Reach;

impl Plugin for Reach {
    fn debug_name(&self) -> &'static str {
        "reach"
    }

    fn output_hook(&mut self, _: &Context, output: &mut FullOutput) {
        if let Some(update) = &mut output.platform_output.accesskit_update {
            take_out(update);
        }
    }
}

/// Moves what is inside something that can be pressed to the top.
fn take_out(update: &mut TreeUpdate) {
    let Some(root) = update.tree.as_ref().map(|t| t.root) else { return };
    let roles: HashMap<NodeId, (Role, Vec<NodeId>)> = update.nodes.iter().map(|(id, n)| (*id, (n.role(), n.children().to_vec()))).collect();
    let mut out = vec![];
    for (id, node) in &mut update.nodes {
        if *id == root || !hides(node) {
            continue;
        }
        let (menus, rest): (Vec<_>, Vec<_>) = node.children().iter().partition(|c| pops_up(&roles, **c));
        if !menus.is_empty() {
            node.set_children(rest);
            out.extend(menus);
        }
    }
    if let Some((_, top)) = update.nodes.iter_mut().find(|(id, _)| *id == root) {
        out.into_iter().for_each(|c| top.push_child(c));
    }
}

/// Whether iOS takes this as one thing with nothing in it.
fn hides(node: &Node) -> bool {
    node.role() != Role::GenericContainer && (node.supports_action(Action::Click) || node.toggled().is_some() || node.value().is_some())
}

/// Whether this is a menu or the like, perhaps in containers that mean nothing.
fn pops_up(roles: &HashMap<NodeId, (Role, Vec<NodeId>)>, id: NodeId) -> bool {
    match roles.get(&id) {
        Some((Role::Menu | Role::Dialog | Role::ListBox | Role::Tooltip, _)) => true,
        Some((Role::GenericContainer, children)) => children.iter().any(|c| pops_up(roles, *c)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect, vec2};

    /// Presses the first button of a small window, and returns the names iOS can find afterwards.
    fn found(reach: bool, combo: bool) -> Vec<String> {
        let ctx = Context::default();
        ctx.enable_accesskit();
        if reach {
            ctx.add_plugin(Reach);
        }
        let mut at = Pos2::ZERO;
        let mut last = None;
        for frame in 0..8 {
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            let events = match frame {
                2 => vec![Event::PointerMoved(at), button(true)],
                3 => vec![button(false)],
                _ => vec![],
            };
            let screen_rect = Some(Rect::from_min_size(Pos2::ZERO, vec2(600.0, 600.0)));
            let time = Some(f64::from(frame) * 0.1);
            let mut out = ctx.run_ui(RawInput { screen_rect, time, events, ..Default::default() }, |ui| {
                let response = if combo {
                    eframe::egui::ComboBox::from_id_salt("c").selected_text("Chosen").show_ui(ui, |ui| ui.button("Inside")).response
                } else {
                    ui.menu_button("Menu", |ui| ui.button("Inside")).response
                };
                at = response.rect.center();
            });
            out.textures_delta.clear();
            last = out.platform_output.accesskit_update.or(last);
        }
        let update = last.expect("accessibility is on");
        let nodes: HashMap<_, _> = update.nodes.into_iter().collect();
        let mut names = vec![];
        let mut todo = vec![update.tree.expect("a first update has a tree").root];
        while let Some(id) = todo.pop() {
            let node = &nodes[&id];
            println!("{id:?} {:?} {:?} click {} -> {:?}", node.role(), node.label(), node.supports_action(Action::Click), node.children());
            names.extend(node.label().map(str::to_owned));
            if !hides(node) {
                todo.extend(node.children());
            }
        }
        names
    }

    #[test]
    fn an_open_menu_can_be_reached() {
        for combo in [false, true] {
            assert!(!found(false, combo).contains(&"Inside".to_owned()), "egui does this itself now: this file can go");
            assert!(found(true, combo).contains(&"Inside".to_owned()));
        }
    }
}
