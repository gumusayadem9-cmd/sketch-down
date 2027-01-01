//! Scenes: adding, changing and going through the saved views.

use super::App;
use crate::page::{Page, free_name};
use eframe::egui::Context;
use std::sync::Arc;

/// Seconds a scene takes to arrive, and is shown while playing.
const TRAVEL: f64 = 1.0;
const TRAVEL_PLAYING: f64 = 2.0;
const PAUSE: f64 = 1.0;

/// The tabs' own state. What they show is in the document.
#[derive(Default)]
pub struct Tabs {
    pub current: Option<usize>,
    /// The scene being renamed, and the text so far.
    pub rename: Option<(usize, bool, String)>,
    play: Option<Play>,
}

#[derive(Clone, Copy)]
enum Play {
    /// On the way to a scene.
    Going,
    /// Showing one until then.
    Until(f64),
}

impl App {
    /// The present view as a scene.
    pub fn present_view(&self, name: String) -> Page {
        Page { name, camera: self.camera, look: self.look, cuts: Some(self.doc.cuts()), ..Page::default() }
    }
    /// The present view, with what is to be seen in it.
    fn present_scene(&mut self, name: String) -> Page {
        let t = &self.doc.tags;
        let off = [
            t.list.iter().filter(|t| !t.visible).map(|t| t.id).collect(),
            t.folders.iter().filter(|f| !f.visible).map(|f| f.id).collect(),
        ];
        Page { off: Some(off), hidden: Some(self.doc.hidden()), axes: Some(self.doc.root()), ..self.present_view(name) }
    }
    /// Hides and shows things as a scene wants it. Like its camera this is no step to undo.
    fn show_as(&mut self, p: &Page) {
        let mut tags = (*self.doc.tags).clone();
        if let Some([off, folders]) = &p.off {
            tags.list.iter_mut().for_each(|t| t.visible = !off.contains(&t.id));
            tags.folders.iter_mut().for_each(|f| f.visible = !folders.contains(&f.id));
        }
        let retagged = tags != *self.doc.tags;
        let lists = p.hidden.as_deref().unwrap_or_default();
        let cuts = p.cuts.as_ref().filter(|c| **c != self.doc.cuts());
        let axes = p.axes.filter(|a| !a.abs_diff_eq(self.doc.root(), 1e-12));
        if retagged || cuts.is_some() || axes.is_some() || self.doc.clone().set_hidden(lists) {
            self.cancel();
            self.doc.tags = Arc::new(tags);
            self.doc.set_hidden(lists);
            cuts.into_iter().for_each(|c| self.doc.set_cuts(c));
            axes.into_iter().for_each(|a| self.doc.set_root(a));
            self.touch();
            self.drop_unseen();
            self.leave_hidden_tag();
        }
    }
    fn edit_pages(&mut self, f: impl FnOnce(&mut Vec<Page>)) {
        self.cancel();
        self.edit_doc(|d| f(Arc::make_mut(&mut d.pages)));
    }
    /// Adds the present view after the current scene.
    pub fn add_page(&mut self) {
        let name = free_name(&self.doc.pages, self.t("Sahne", "Scene"));
        let page = self.present_scene(name);
        let n = self.doc.pages.len();
        let at = self.tabs.current.map_or(n, |i| (i + 1).min(n));
        self.edit_pages(|p| p.insert(at, page));
        self.tabs.current = Some(at);
    }
    pub fn update_page(&mut self, i: usize) {
        if let Some(old) = self.doc.pages.get(i).cloned() {
            let page = self.present_scene(old.name.clone());
            if old != page {
                self.edit_pages(|p| p[i] = page);
            }
            self.tabs.current = Some(i);
        }
    }
    pub fn delete_page(&mut self, i: usize) {
        if i < self.doc.pages.len() {
            self.edit_pages(|p| _ = p.remove(i));
            self.tabs.current = match self.tabs.current {
                Some(c) if c > i => Some(c - 1),
                Some(c) if c == i => None,
                c => c,
            };
        }
    }
    /// Swaps a scene with its left or right neighbour.
    pub fn move_page(&mut self, i: usize, right: bool) {
        let j = if right { i + 1 } else { i.wrapping_sub(1) };
        if i.max(j) < self.doc.pages.len() {
            self.edit_pages(|p| p.swap(i, j));
            self.tabs.current = self.tabs.current.map(|c| if c == i { j } else if c == j { i } else { c });
        }
    }
    pub fn rename_page(&mut self, i: usize, name: &str) {
        let name = name.trim().to_owned();
        if !name.is_empty() && self.doc.pages.get(i).is_some_and(|p| p.name != name) {
            self.edit_pages(|p| p[i].name = name);
        }
    }

    pub fn go_page(&mut self, i: usize) {
        self.tabs.play = None;
        self.show_page(i, TRAVEL);
    }
    fn show_page(&mut self, i: usize, seconds: f64) {
        if let Some(p) = self.doc.pages.get(i).cloned() {
            let camera = p.camera;
            self.look = p.look;
            self.show_as(&p);
            self.tabs.current = Some(i);
            self.fly_to(camera, seconds);
        }
    }
    /// The next or previous scene, going round.
    pub fn turn_page(&mut self, by: isize) {
        if let Some(i) = self.neighbour(by) {
            self.go_page(i);
        }
    }
    fn neighbour(&self, by: isize) -> Option<usize> {
        let n = self.doc.pages.len() as isize;
        let first = if by > 0 { 0 } else { n - 1 };
        (n > 0).then(|| self.tabs.current.filter(|c| (*c as isize) < n).map_or(first, |c| (c as isize + by).rem_euclid(n)) as usize)
    }

    pub fn playing(&self) -> bool {
        self.tabs.play.is_some()
    }
    pub fn play(&mut self, on: bool) {
        self.tabs.play = None;
        if let (true, Some(i)) = (on, self.neighbour(1)) {
            self.show_page(i, TRAVEL_PLAYING);
            self.tabs.play = Some(Play::Going);
        }
    }
    /// Goes on to the next scene when it is time.
    pub fn advance_play(&mut self, ctx: &Context) {
        let Some(play) = self.tabs.play else { return };
        let now = ctx.input(|i| i.time);
        match play {
            Play::Going if !self.flying() => {
                self.tabs.play = Some(Play::Until(now + PAUSE));
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(PAUSE));
            }
            Play::Until(t) if now >= t => {
                self.play(true);
                ctx.request_repaint();
            }
            Play::Until(t) => ctx.request_repaint_after(std::time::Duration::from_secs_f64(t - now)),
            Play::Going => {}
        }
    }
}
