//! Folding categories ("drop-downs") that remember which ones are open across redraws.

use adw::prelude::*;
use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

#[derive(Default)]
pub struct Folds {
    open: RefCell<HashSet<String>>,
    seen: RefCell<HashSet<String>>,
}

impl Folds {
    /// A fold titled `title` showing how many are inside. New folds start open if `open_new`;
    /// after that each stays the way the person left it, unless `force_open` (a search is typed).
    pub fn make(self: &Rc<Self>, title: &str, count: usize, open_new: bool, force_open: bool) -> adw::ExpanderRow {
        let key = title.to_string();
        if self.seen.borrow_mut().insert(key.clone()) && open_new {
            self.open.borrow_mut().insert(key.clone());
        }
        let row = adw::ExpanderRow::builder().title(glib_escape(title)).subtitle(if count == 1 { "1 item".to_string() } else { format!("{count} items") }).build();
        row.set_expanded(force_open || self.open.borrow().contains(&key));
        let me = self.clone();
        row.connect_expanded_notify(move |r| {
            if r.is_expanded() {
                me.open.borrow_mut().insert(key.clone());
            } else {
                me.open.borrow_mut().remove(&key);
            }
        });
        row
    }
}

fn glib_escape(s: &str) -> String {
    gtk::glib::markup_escape_text(s).to_string()
}
