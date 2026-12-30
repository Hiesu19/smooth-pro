//! Where the islands of one screen go.
use crate::state::State;
use crate::ui::Ctx;
use crate::views::bar;
use smooth_compose::painter::Shared;
use smooth_core::config::{Alignment, Bar, Edge, Island, Priority, Vertical};
use smooth_core::layout::{align, fit_apps, grow, pin_system, row, Item, Placed};
use smooth_core::{rect, Rect};
use std::cmp::Ordering;

pub const MARGIN: f32 = 8.0;
/// The strip kept free for the bar.
pub fn strip(st: &State, ctx: Ctx) -> f32 {
    let edge = st.edge(ctx.monitor);
    let edge_to_edge = st.cfg.bar.geometry.edge_to_edge && st.cfg.bar.geometry.shape != smooth_core::config::BarShape::Islands;
    let margin = if edge_to_edge { 0.0 } else { st.margin(ctx.monitor) };
    if edge.vertical() {
        let second = if ctx.wrapped == 0 { 0.0 } else { st.cfg.bar.vertical_width() + st.gap(ctx.monitor) };
        st.cfg.bar.vertical_width() + margin + 4.0 + second
    } else {
        let second = if ctx.wrapped == 0 { 0.0 } else { st.cfg.bar.height() + st.gap(ctx.monitor) };
        let base = if st.apps_only_on(ctx.monitor) { st.cfg.bar.height() } else { st.cfg.bar.home_height() };
        base + margin + 4.0 + second
    }
}

/// Use excess space between anchored groups. When the row fills up it naturally
/// returns to the minimum gap. Settings retain the original order within each group.
fn position(st: &State, bar: &Bar, ctx: Ctx, span: f32, placed: &mut [Placed<Island>], gap: f32, margin: f32) {
    let monitor = ctx.monitor;
    let g = &bar.geometry;
    let pinned = st.tray_right(monitor);
    let alignment = st.alignment(monitor);
    let (n, limit) = if pinned { pin_system(placed, span, gap, margin) } else { (placed.len(), span - margin) };
    let row = &mut placed[..n];
    let anchor = |i: &Placed<Island>| bar.anchor(i.kind).unwrap_or(alignment);
    let mut left = margin;
    let mut right = limit;
    let move_group = |group: &mut [Placed<Island>], x: f32| {
        if let Some(p) = group.first() {
            let dx = x - p.x;
            for p in group {
                p.x += dx;
            }
        }
    };
    if !bar.has_anchors() {
        align(row, span, gap, margin, alignment, bar.center_apps, false);
        if let (Some(first), Some(last)) = (row.first(), row.last()) {
            let x = (first.x + g.offset as f32).min(first.x + right - (last.x + last.w)).max(left);
            move_group(row, x);
        }
        return;
    }
    let left_count = row.iter().take_while(|i| anchor(i) == Alignment::Left).count();
    let right_count = row.iter().rev().take_while(|i| anchor(i) == Alignment::Right).count();
    let (left_side, rest) = row.split_at_mut(left_count);
    let (middle, right_side) = rest.split_at_mut(rest.len() - right_count);
    move_group(left_side, left);
    if let Some(p) = left_side.last() {
        left = p.x + p.w + gap;
    }
    for p in right_side.iter_mut().rev() {
        p.x = right - p.w;
        right = p.x - gap;
    }
    if let (Some(first), Some(last)) = (middle.first(), middle.last()) {
        let end = last.x + last.w;
        let center = middle.iter().find(|p| bar.center_apps && p.kind == Island::Apps).map_or((first.x + end) / 2.0, |p| p.x + p.w / 2.0);
        let delta = (span / 2.0 - center + g.offset as f32).min(right - end).max(left - first.x);
        let x = first.x + delta;
        move_group(middle, x);
    }
}

/// Places in units of the interface, on a screen of `w`×`h` such units. Fills in `ctx.apps`.
/// `grown`: an island that has turned into a panel of that size; the others make room for it.
pub fn islands(st: &State, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    place_islands(st, &st.cfg.bar, sh, ctx, grown)
}

pub fn drag_preview(st: &State, sh: &Shared, ctx: Ctx, drag: &smooth_core::layout::IslandDrag, places: &mut [(Island, Rect)]) {
    let mut bar = st.cfg.bar.clone();
    bar.move_on(drag.item(), drag.target(), st.tray_right(ctx.monitor), st.alignment(ctx.monitor));
    let mut preview = ctx;
    let target = place_islands(st, &bar, sh, &mut preview, None);
    let vertical = st.edge(ctx.monitor).vertical();
    for (tile, r) in places.iter_mut() {
        if let Some((_, dest)) = target.iter().find(|(i, _)| i == tile && ctx.second_row(*i) == preview.second_row(*i)) {
            if vertical {
                r.y = dest.y;
            } else {
                r.x = dest.x;
            }
        }
    }
    drag.follow_pointer(places, if vertical { ctx.h } else { ctx.w });
}

fn place_islands(st: &State, bar: &Bar, sh: &Shared, ctx: &mut Ctx, grown: Option<(Island, (f32, f32))>) -> Vec<(Island, Rect)> {
    let edge = st.edge(ctx.monitor);
    let vertical = edge.vertical();
    let pinned = st.tray_right(ctx.monitor);
    let alignment = st.alignment(ctx.monitor);
    let apps_only = st.apps_only_on(ctx.monitor);
    let home_in_row = !apps_only && st.home_in_row();
    let mut order = if apps_only { vec![Island::Apps] } else { bar.arranged_on(pinned, st.display(ctx.monitor)) };
    if !apps_only {
        order.retain(|&i| st.widget_ready(ctx.monitor, i));
        if !home_in_row {
            order.retain(|i| *i != Island::Pill);
        }
    }
    let g = &bar.geometry;
    bar.sort_by_anchor(&mut order, alignment, pinned);
    let gap = st.gap(ctx.monitor);
    let main_span = if vertical { ctx.h } else { ctx.w };
    let cross_span = if vertical { ctx.w } else { ctx.h };
    let thick = if !vertical && apps_only { bar.height() } else { bar.home_thickness(edge) };
    let limit = (main_span * g.width as f32 / 100.0).max(if vertical { 360.0 } else { 540.0 }).min(main_span);
    let margin = MARGIN + (main_span - limit) / 2.0;
    let priority = |i: &Island| g.priority.get(i).copied().unwrap_or_default();
    let pivot = if home_in_row { Island::Pill } else { Island::Apps };
    let mid = order.iter().position(|i| *i == pivot).unwrap_or(0);
    ctx.extra = 0;
    for &i in order.iter().filter(|i| !i.fixed() && !i.system() && priority(i) == Priority::Overflow) {
        ctx.extra |= 1 << i as u32;
    }
    let measure = |ctx: Ctx, i: Island| {
        let s = bar::size(st, sh, ctx, i);
        if vertical {
            s.1
        } else {
            s.0
        }
    };
    let mut items: Vec<_> = order.iter().map(|i| Item { kind: *i, w: if *i == Island::Apps { 0.0 } else { measure(*ctx, *i) } }).collect();
    // Keep the user's position in the order even when all favourite apps are closed.
    items.retain(|i| i.kind != Island::Tray || i.w > 0.0);
    items.retain(|i| i.kind.fixed() || i.kind.system() || priority(&i.kind) != Priority::Overflow);
    for i in items.iter_mut().filter(|i| !i.kind.fixed() && !i.kind.system()) {
        let min = g.min_width.get(&i.kind).copied().unwrap_or(0) as f32;
        let max = g.max_width.get(&i.kind).copied().filter(|&w| w > 0).map_or(f32::INFINITY, |n| n.max(34) as f32);
        i.w = i.w.max(min).min(max);
    }
    // The apps take what the others leave.
    let n = st.tasks_on(ctx.monitor).len();
    ctx.wrapped = 0;
    let mut second = Vec::new();
    if g.wrap_widgets && g.shape == smooth_core::config::BarShape::Islands {
        let available = main_span - 2.0 * margin;
        let slots = n + usize::from(ctx.extra != 0);
        let required = items.iter().map(|i| i.w + gap).sum::<f32>() - gap + bar.app_pad() + slots as f32 * bar.app_slot();
        if required > available && cross_span > 3.0 * thick + gap + st.margin(ctx.monitor) {
            let mut remaining = available;
            items.retain(|item| {
                if item.kind.fixed() || item.kind.system() || item.w > remaining {
                    return true;
                }
                ctx.wrapped |= 1 << item.kind as u32;
                second.push(*item);
                remaining -= item.w + gap;
                false
            });
        }
    }
    loop {
        let others: f32 = items.iter().filter(|i| i.kind != Island::Apps).map(|i| i.w + gap).sum();
        let (least, room) = (bar.app_pad(), main_span - margin * 2.0 - others);
        ctx.apps = if ctx.extra == 0 { fit_apps(n, bar.app_slot(), least, room) } else { n.min(((room - least) / bar.app_slot()).floor().max(1.0) as usize - 1) };
        if ctx.apps >= n.min(4) && room >= least + if n > 0 || ctx.extra != 0 { bar.app_slot() } else { 0.0 } {
            break;
        }
        // Too tight: apps matter more than the widgets, and those furthest from the pill go first.
        let far = |i: &Item<Island>| order.iter().position(|o| *o == i.kind).unwrap_or(mid).abs_diff(mid);
        if let Some(fold) = items.iter_mut().filter(|i| !i.kind.fixed() && !i.kind.system() && priority(&i.kind) == Priority::Fold && i.w > 44.0).max_by_key(|i| far(i)) {
            fold.w = 44.0;
            continue;
        }
        let Some(out) = items.iter().filter(|i| !i.kind.fixed() && !i.kind.system()).max_by_key(|i| (priority(&i.kind) != Priority::Keep, far(i))).map(|i| i.kind) else { break };
        ctx.extra |= 1 << out as u32;
        items.retain(|i| i.kind != out);
    }
    for i in items.iter_mut().filter(|i| i.kind == Island::Apps) {
        i.w = measure(*ctx, Island::Apps);
    }
    // A long notification can still be wider than the remaining space on high-DPI screens.
    let rest: f32 = items.iter().filter(|i| i.kind != Island::Pill).map(|i| i.w).sum();
    let gaps = items.len().saturating_sub(1).max(1) as f32;
    // On a very narrow screen reduce spacing only after all optional widgets have given way.
    let room = main_span - 2.0 * margin - rest;
    let minimum = if home_in_row { thick } else { 0.0 };
    let gap = gap.min(((room - minimum) / gaps).floor().max(0.0));
    let available = room - gap * gaps;
    if let Some(pill) = items.iter_mut().find(|i| i.kind == Island::Pill) {
        pill.w = pill.w.min(available.floor().max(thick));
    }
    let mut placed = row(&items, main_span, gap);
    position(st, bar, *ctx, main_span, &mut placed, gap, margin);
    let grown = grown.filter(|_| !vertical);
    if let Some((i, s)) = grown {
        // A panel stays over its island, and one from the side opens away from the pill.
        let at = order.iter().position(|o| *o == i).unwrap_or(mid);
        let hold = match at.cmp(&mid) {
            _ if i == Island::Status && pinned => 1.0,
            Ordering::Less => 1.0,
            Ordering::Equal => 0.5,
            Ordering::Greater => 0.0,
        };
        placed = grow(&placed, i, s.0, hold, main_span, gap, MARGIN);
        if pinned && i == Island::Status {
            align(&mut placed, main_span, gap, MARGIN, alignment, bar.center_apps, true);
        } else if pinned {
            pin_system(&mut placed, main_span, gap, MARGIN);
        }
    }
    let side = st.margin(ctx.monitor);
    if vertical {
        let col_w = bar.vertical_width();
        let x = if edge == Edge::Left { side } else { ctx.w - side - col_w };
        let mut output: Vec<_> = placed.into_iter().map(|p| (p.kind, rect(x, p.x, col_w, p.w))).collect();
        if !second.is_empty() {
            let mut second = row(&second, main_span, st.gap(ctx.monitor));
            position(st, bar, *ctx, main_span, &mut second, st.gap(ctx.monitor), margin);
            let offset = side + col_w + st.gap(ctx.monitor);
            let sx = if edge == Edge::Left { offset } else { ctx.w - offset - col_w };
            output.extend(second.into_iter().map(|p| (p.kind, rect(sx, p.x, col_w, p.w))));
        }
        return output;
    }
    let bottom = edge == Edge::Bottom;
    let line = if bottom { ctx.h - side - thick / 2.0 } else { side + thick / 2.0 };
    let place = |p: Placed<Island>| {
        let normal = if p.kind == Island::Pill { thick } else { bar.height() };
        let line = line
            + match g.vertical {
                Vertical::Center => 0.0,
                Vertical::Top => (normal - thick) / 2.0,
                Vertical::Bottom => (thick - normal) / 2.0,
            };
        let h = match grown {
            Some((i, s)) if i == p.kind => s.1,
            _ if p.kind == Island::Pill => bar::pill_height(st),
            _ => bar.height(),
        };
        // Open panels grow away from the screen edge.
        let y = if grown.is_some_and(|(i, _)| i == p.kind) {
            if bottom {
                line + normal / 2.0 - h
            } else {
                line - normal / 2.0
            }
        } else {
            line - h / 2.0
        };
        (p.kind, rect(p.x, y, p.w, h))
    };
    let mut output: Vec<_> = placed.into_iter().map(place).collect();
    if !second.is_empty() {
        let mut second = row(&second, main_span, st.gap(ctx.monitor));
        position(st, bar, *ctx, main_span, &mut second, st.gap(ctx.monitor), margin);
        let offset = side + thick + st.gap(ctx.monitor);
        let height = bar.height();
        let y = if bottom { ctx.h - offset - height } else { offset };
        output.extend(second.into_iter().map(|p| (p.kind, rect(p.x, y, p.w, height))));
    }
    output
}

pub fn rail(st: &State, ctx: Ctx, places: &[(Island, Rect)]) -> (Rect, Vec<f32>) {
    let g = &st.cfg.bar.geometry;
    let first = places[0].1;
    let last = places.last().unwrap().1;
    let edge_to_edge = g.edge_to_edge && g.shape != smooth_core::config::BarShape::Islands;
    let margin = if edge_to_edge { 0.0 } else { st.margin(ctx.monitor) };
    let edge = st.edge(ctx.monitor);
    if edge.vertical() {
        let (y, h) = if g.stretch || edge_to_edge { (0.0, ctx.h) } else { (first.y, last.bottom() - first.y) };
        let w = if edge_to_edge { st.cfg.bar.vertical_width() + 4.0 } else { st.cfg.bar.vertical_width() };
        let x = if edge == Edge::Left { margin } else { ctx.w - margin - w };
        let lines = if g.shape == smooth_core::config::BarShape::Divided { places.windows(2).map(|p| (p[0].1.bottom() + p[1].1.y) / 2.0).collect() } else { vec![] };
        return (rect(x, y, w, h), lines);
    }
    let (x, w) = if g.stretch || edge_to_edge { (0.0, ctx.w) } else { (first.x, last.right() - first.x) };
    let h = if edge_to_edge { (if st.apps_only_on(ctx.monitor) { st.cfg.bar.height() } else { st.cfg.bar.home_height() }) + 4.0 } else { st.cfg.bar.height() };
    let y = if edge == Edge::Top { margin } else { ctx.h - margin - h };
    let lines = if g.shape == smooth_core::config::BarShape::Divided { places.windows(2).map(|p| (p[0].1.right() + p[1].1.x) / 2.0).collect() } else { vec![] };
    (rect(x, y, w, h), lines)
}

/// Keep the whole row clear, including any wrapped widgets.
pub fn popover(st: &State, ctx: Ctx, from: Rect, size: (f32, f32)) -> Rect {
    let gap = if st.zoom_on() { 16.0 } else { 10.0 };
    let edge = st.edge(ctx.monitor);
    if edge.vertical() {
        let inset = strip(st, ctx) - 4.0 + gap;
        let w = size.0.min((ctx.w - inset - MARGIN).max(1.0));
        let h = size.1.min((ctx.h - 2.0 * MARGIN).max(1.0));
        let x = if edge == Edge::Left { inset } else { ctx.w - inset - w };
        let y = (from.cy() - h / 2.0).clamp(MARGIN, (ctx.h - h - MARGIN).max(MARGIN));
        return rect(x, y, w, h);
    }
    let inset = strip(st, ctx) - 4.0 + gap;
    let w = size.0.min((ctx.w - 2.0 * MARGIN).max(1.0));
    let h = size.1.min((ctx.h - inset - MARGIN).max(1.0));
    let x = (from.cx() - w / 2.0).clamp(MARGIN, (ctx.w - w - MARGIN).max(MARGIN));
    let y = if edge == Edge::Bottom { ctx.h - inset - h } else { inset };
    rect(x, y, w, h)
}

/// A panel of size `s` that floats next to `from`, away from the edge.
pub fn above(st: &State, ctx: Ctx, from: Rect, s: (f32, f32), gap: f32) -> Rect {
    let edge = st.edge(ctx.monitor);
    let offset = strip(st, ctx) - 4.0;
    if edge.vertical() {
        let y = (from.cy() - s.1 / 2.0).clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN));
        let x = if edge == Edge::Left { from.right().max(offset - 3.0) + gap } else { from.x.min(ctx.w - offset + 3.0) - gap - s.0 };
        return rect(x.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), y, s.0, s.1);
    }
    let x = (from.cx() - s.0 / 2.0).clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN));
    let bottom = ctx.h - offset;
    let y = if edge == Edge::Bottom { from.y.min(bottom + 3.0) - gap - s.1 } else { from.bottom().max(offset - 3.0) + gap };
    rect(x, y.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
/// A menu at a point: beside the pointer, or next to the bar, never off the screen.
pub fn at(st: &State, ctx: Ctx, x: f32, y: f32, s: (f32, f32)) -> Rect {
    let edge = st.edge(ctx.monitor);
    let strip = strip(st, ctx);
    if edge.vertical() {
        let left = edge == Edge::Left;
        if if left { x < strip } else { x > ctx.w - strip } {
            return above(st, ctx, rect(if left { strip } else { ctx.w - strip }, y, 0.0, 0.0), s, 4.0);
        }
    } else {
        let bottom = edge == Edge::Bottom;
        if if bottom { y > ctx.h - strip } else { y < strip } {
            return above(st, ctx, rect(x, if bottom { ctx.h - strip } else { strip }, 0.0, 0.0), s, 4.0);
        }
    }
    let left = if x + s.0 > ctx.w - MARGIN { x - s.0 } else { x };
    let top = if y + s.1 > ctx.h - MARGIN { y - s.1 } else { y };
    rect(left.clamp(MARGIN, (ctx.w - s.0 - MARGIN).max(MARGIN)), top.clamp(MARGIN, (ctx.h - s.1 - MARGIN).max(MARGIN)), s.0, s.1)
}
pub fn middle(ctx: Ctx, s: (f32, f32)) -> Rect {
    rect(((ctx.w - s.0) / 2.0).round(), ((ctx.h - s.1) / 2.0 - 12.0).max(MARGIN).round(), s.0, s.1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_compose::Gfx;
    fn screen(w: f32, h: f32) -> (Ctx, State) {
        let look = smooth_platform::util::SystemLook { dark: true, transparency: true, animations: true, h24: true, language: smooth_core::config::Lang::En, accent: None };
        (Ctx { wrapped: 0, extra: 0, apps: 0, monitor: 0, w, h }, State::new(Default::default(), look))
    }
    fn shared() -> Shared {
        Gfx::fonts().unwrap()
    }

    #[test]
    fn first_run_keeps_home_and_apps_left_and_only_shows_available_widgets() {
        use Island::*;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg = smooth_core::config::Config::first_run();
        st.tasks = (0..16).map(|id| smooth_core::tasks::Task { id: id.to_string(), windows: vec![id], pinned: false }).collect();
        let row = islands(&st, &sh, &mut ctx, None);
        assert_eq!(row.iter().map(|p| p.0).collect::<Vec<_>>(), [Pill, Apps, Cpu, Memory, Network, Status]);
        assert_eq!(row[0].1.x, MARGIN);
        assert_eq!(row[1].1.x, row[0].1.right() + st.gap(ctx.monitor));
        assert!(row[2].1.x > ctx.w / 2.0);
        assert_eq!(ctx.apps, st.tasks.len());

        st.net.devices.push(smooth_platform::net::Bluetooth { id: "mouse".into(), name: "Mouse".into(), connected: true, battery: Some(72) });
        st.battery = Some(smooth_platform::power::Battery { percent: 100, plugged: false, saver: false, charging: false, minutes: None });
        st.keyboards.layouts.push(smooth_platform::keyboard::Layout { code: "ENG".into(), region: "US".into(), ..Default::default() });
        for width in [1920.0, 1366.0, 1280.0, 1024.0, 900.0, 768.0, 640.0, 540.0] {
            ctx.w = width;
            let row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(row[0].1.x, MARGIN);
            assert_eq!(row[1].0, Apps);
            assert_eq!(row.last().unwrap().1.right(), width - MARGIN);
            assert!(row.windows(2).all(|p| p[0].1.right() <= p[1].1.x), "width {width}: {row:?}");
            let overflow = crate::views::widgets::more(&st, ctx);
            assert_eq!(ctx.apps + overflow.len(), st.tasks.len() + ctx.extra.count_ones() as usize);
        }
    }

    #[test]
    fn joined_rail_can_touch_screen_edges() {
        use smooth_core::config::BarShape;
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.geometry.shape = BarShape::Joined;
        st.cfg.bar.geometry.stretch = false;
        let places = vec![(Island::Apps, rect(120.0, 1040.0, 240.0, 40.0)), (Island::Status, rect(600.0, 1040.0, 120.0, 40.0))];

        let ordinary = rail(&st, ctx, &places).0;
        assert_eq!((ordinary.x, ordinary.w, ordinary.y), (120.0, 600.0, 1032.0));

        st.cfg.bar.geometry.edge_to_edge = true;
        let flush = rail(&st, ctx, &places).0;
        assert_eq!((flush.x, flush.w, flush.y), (0.0, 1920.0, 1036.0));
        assert_eq!((flush.h, strip(&st, ctx)), (44.0, st.cfg.bar.home_height() + 4.0));
    }
    #[test]
    fn physical_margins_match_on_fractional_dpi_and_widget_overflow() {
        use smooth_core::config::{HomeMode, Size};
        let fonts = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Island::Pill, Island::Apps, Island::Disk, Island::Network, Island::Cpu, Island::Memory, Island::Tray, Island::Status];
        st.cfg.tray.align_right = false;
        st.cfg.bar.spacing = 9;
        st.tasks = (0..20).map(|i| smooth_core::tasks::Task { id: i.to_string(), windows: vec![i], pinned: false }).collect();
        for (width, height) in [(1280, 720), (1366, 768), (1920, 1080), (2560, 1440), (3840, 2160)] {
            for dpi in [1.0, 1.25, 1.5, 2.0] {
                for &size in Size::ALL {
                    let scale = dpi * size.factor();
                    ctx.w = width as f32 / scale;
                    ctx.h = height as f32 / scale;
                    for &mode in &[HomeMode::Greeting, HomeMode::Hidden] {
                        st.cfg.bar.home_tile.mode = mode;
                        for &edge in Edge::ALL {
                            st.cfg.bar.edge = edge;
                            let row = islands(&st, &fonts, &mut ctx, None);
                            let first = crate::surface::px(row[0].1, scale);
                            let last = crate::surface::px(row.last().unwrap().1, scale);
                            if edge.vertical() {
                                if ctx.h >= 360.0 {
                                    assert!(first.y >= 0.0 && last.bottom() <= height as f32, "{edge:?} {width}x{height} {scale} {mode:?} {row:?}");
                                    assert!((first.y + last.bottom() - height as f32).abs() <= 1.0, "{edge:?} {width}x{height} {scale} {mode:?} {row:?}");
                                    assert!(row.windows(2).all(|p| p[0].1.bottom() <= p[1].1.y + 0.001));
                                }
                            } else {
                                assert!(first.x >= 0.0 && last.right() <= width as f32, "{edge:?} {width} {scale} {mode:?} {row:?}");
                                assert!((first.x + last.right() - width as f32).abs() <= 1.0, "{edge:?} {width} {scale} {mode:?} {row:?}");
                                assert!(row.windows(2).all(|p| p[0].1.right() <= p[1].1.x + 0.001));
                            }
                            assert_eq!(row.iter().any(|p| p.0 == Island::Pill), mode == HomeMode::Greeting);
                            assert!(row.iter().any(|p| p.0 == Island::Apps));
                            assert!(row.iter().any(|p| p.0 == Island::Status));
                            let extra = crate::views::widgets::more(&st, ctx);
                            assert_eq!(ctx.apps + extra.len(), 20 + ctx.extra.count_ones() as usize);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wrapping_changes_the_reserved_area_only_when_the_second_line_is_needed() {
        let fonts = shared();
        let (mut ctx, mut st) = screen(920.0, 720.0);
        st.cfg.bar.home_tile.mode = smooth_core::config::HomeMode::Hidden;
        st.cfg.bar.geometry.wrap_widgets = true;
        st.cfg.bar.order = vec![Island::Apps, Island::Network, Island::Disk, Island::Memory, Island::Cpu, Island::Tray, Island::Status];
        st.tasks = (0..15).map(|n| smooth_core::tasks::Task { id: n.to_string(), windows: vec![n], pinned: false }).collect();
        let total = strip(&st, ctx);
        for &edge in &[Edge::Bottom, Edge::Top] {
            st.cfg.bar.edge = edge;
            ctx.w = 920.0;
            let widgets = islands(&st, &fonts, &mut ctx, None);
            assert!(ctx.second_row(Island::Network));
            assert!(!ctx.second_row(Island::Apps));
            assert_eq!(strip(&st, ctx), total + st.cfg.bar.height() + st.gap(0));
            for (n, (_, a)) in widgets.iter().enumerate() {
                assert!(a.x >= 0.0 && a.right() <= ctx.w);
                for (_, b) in &widgets[n + 1..] {
                    assert!(a.right() <= b.x || b.right() <= a.x || a.bottom() <= b.y || b.bottom() <= a.y);
                }
                let panel = popover(&st, ctx, *a, (300.0, 480.0));
                assert!(panel.bottom() <= a.y || panel.y >= a.bottom());
            }
            let panel = popover(&st, ctx, widgets[0].1, (300.0, 62.0));
            st.toast = Some(crate::state::Toast {
                note: smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Test".into(), body: "Test".into(), at: st.now, ..Default::default() },
                until: std::time::Instant::now() + std::time::Duration::from_secs(10),
                to: crate::state::To::Sender,
            });
            assert!(st.home_popup());
            assert_eq!(islands(&st, &fonts, &mut ctx, None), widgets);
            assert_eq!(popover(&st, ctx, widgets[0].1, (300.0, 62.0)), panel);
            st.toast = None;
            ctx.w = 2560.0;
            let wide = islands(&st, &fonts, &mut ctx, None);
            assert_eq!(ctx.wrapped, 0);
            assert_eq!(wide.len(), widgets.len());
            assert_eq!(strip(&st, ctx), total);
            assert_eq!(ctx.apps, 15);
        }
    }

    #[test]
    fn hidden_home_leaves_neither_space_nor_an_anchor() {
        use smooth_core::config::{Alignment, HomeMode};
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Island::Pill, Island::Apps, Island::Network, Island::Status];
        let saved = st.cfg.bar.order.clone();
        for mode in [HomeMode::Activity, HomeMode::Hidden] {
            st.cfg.bar.home_tile.select(mode);
            for align in Alignment::ALL {
                st.cfg.bar.alignment = *align;
                for pin in [false, true] {
                    st.cfg.tray.align_right = pin;
                    let list = islands(&st, &sh, &mut ctx, None);
                    assert!(list.iter().all(|(i, _)| *i != Island::Pill));
                    assert!(list.windows(2).all(|a| a[0].1.right() + st.cfg.bar.spacing as f32 <= a[1].1.x));
                    if !pin && *align == Alignment::Center {
                        assert!((list.first().unwrap().1.x + list.last().unwrap().1.right() - ctx.w).abs() <= 1.0);
                    }
                }
            }
        }
        st.cfg.bar.home_tile.toggle();
        assert_eq!(st.cfg.bar.home_tile.mode, HomeMode::Activity);
        assert_eq!(st.cfg.bar.order, saved);
        st.volume_until = Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
        assert!(st.home_popup() && !st.home_in_row());
        st.cfg.bar.home_tile.transient = smooth_core::config::Popups::Off;
        assert!(!st.home_popup());
    }

    #[test]
    fn tray_only_takes_space_for_visible_pins() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let original = islands(&st, &sh, &mut ctx, None);
        st.cfg.bar.toggle_tray_pin("app:chat:1");
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        let shown = islands(&st, &sh, &mut ctx, None);
        assert!(shown.iter().any(|(i, r)| *i == Island::Tray && r.w > 0.0));
        st.tray[0].hidden = true;
        assert_eq!(islands(&st, &sh, &mut ctx, None), original);
        st.tray[0].hidden = false;
        assert_eq!(islands(&st, &sh, &mut ctx, None), shown);
        for i in 2..=30 {
            let mut other = st.tray[0].clone();
            other.pin_key = format!("app:chat:{i}");
            st.cfg.bar.toggle_tray_pin(&other.pin_key);
            st.tray.push(other);
        }
        let width = bar::size(&st, &sh, ctx, Island::Tray).0;
        assert!(width > 42.0 && width <= ctx.w * 0.2);
    }

    #[test]
    fn overflow_is_reachable_before_the_first_pin_on_either_edge() {
        let sh = shared();
        for w in [640.0, 800.0, 1280.0, 1920.0, 2560.0] {
            let (mut ctx, mut st) = screen(w, 900.0);
            st.cfg.tray.align_right = true;
            let mut icon = smooth_platform::tray::Icon::default();
            icon.pin_key = "app:chat:1".into();
            icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
            st.tray.push(icon);
            for edge in [Edge::Bottom, Edge::Top] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                assert_eq!(row[row.len() - 2].0, Island::Tray);
                assert_eq!(row.last().unwrap().1.right(), w - MARGIN);
                assert!(row[0].1.x >= MARGIN);
                assert!(row.windows(2).all(|r| r[0].1.right() + st.cfg.bar.spacing as f32 <= r[1].1.x), "{row:?}");
            }
            st.cfg.tray.chevron = false;
            assert!(!islands(&st, &sh, &mut ctx, None).iter().any(|(i, _)| *i == Island::Tray));
        }
    }
    #[test]
    fn narrow_bar_keeps_the_tray_clear_of_apps_and_notifications() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.tray.touch_keyboard = true;
        st.cfg.tray.seconds = true;
        st.cfg.tray.two_rows = false;
        st.cfg.general.clock = smooth_core::config::Clock::H12;
        st.keyboards.layouts.push(smooth_platform::keyboard::Layout { code: "ENG".into(), region: "US".into(), ..Default::default() });
        st.in_use.camera.push("Camera".into());
        st.in_use.microphone.push("Mic".into());
        st.in_use.location.push("Maps".into());
        st.battery = Some(smooth_platform::power::Battery { percent: 100, plugged: true, saver: false, charging: false, minutes: None });
        for i in 0..30 {
            let mut t = smooth_platform::tray::Icon::default();
            t.pin_key = format!("app:chat:{i}");
            t.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
            st.cfg.bar.toggle_tray_pin(&t.pin_key);
            st.tasks.push(smooth_core::tasks::Task { id: t.pin_key.clone(), windows: vec![], pinned: true });
            st.tray.push(t);
        }
        st.toast = Some(crate::state::Toast {
            note: smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Mail".into(), body: "A long notification".repeat(10), at: st.now, ..Default::default() },
            until: std::time::Instant::now() + std::time::Duration::from_secs(10),
            to: crate::state::To::Sender,
        });
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            for (width, gap) in [1920.0, 1366.0, 1280.0, 960.0, 900.0, 854.0, 800.0, 768.0, 640.0, 540.0].into_iter().flat_map(|w| [(w, 8), (w, 20)]) {
                st.cfg.bar.spacing = gap;
                ctx.w = width;
                let row = islands(&st, &sh, &mut ctx, None);
                assert!(row[0].1.x >= MARGIN && row.last().unwrap().1.right() <= width - MARGIN, "width {width}: {row:?}");
                let gap = row[1].1.x - row[0].1.right();
                assert!((8.0..=st.cfg.bar.spacing as f32).contains(&gap), "width {width}: {row:?}");
                assert!(row.windows(2).all(|a| a[0].1.right() + gap == a[1].1.x), "width {width}: {row:?}");
                assert!(row.iter().any(|(i, r)| *i == Island::Apps && r.w >= 2.0 * bar::SLOT));
                let icons = st.tray_icons(width);
                assert_eq!(icons.visible.len() + icons.overflow.len(), st.tray.len());
            }
        }
    }

    #[test]
    fn toast_is_centred_on_the_normal_bar_row_at_both_edges() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.toast = Some(crate::state::Toast {
            note: smooth_platform::notify::Note { id: 1, app: "Mail".into(), aumid: String::new(), title: "Mail".into(), body: "A message".into(), at: st.now, ..Default::default() },
            until: std::time::Instant::now() + std::time::Duration::from_secs(10),
            to: crate::state::To::Sender,
        });
        let home = st.cfg.bar.home_height();
        let height = bar::pill_height(&st);
        assert_eq!(height, home, "an inline alert must fit the row even at zero margin");
        let side = st.margin(ctx.monitor);
        for edge in [Edge::Top, Edge::Bottom] {
            st.cfg.bar.edge = edge;
            let pill = islands(&st, &sh, &mut ctx, None).into_iter().find(|(i, _)| *i == Island::Pill).unwrap().1;
            let centre = pill.y + pill.h / 2.0;
            let expected = if edge == Edge::Top { side + home / 2.0 } else { ctx.h - side - home / 2.0 };
            assert!((pill.h - height).abs() < 0.01);
            assert!((centre - expected).abs() < 0.01, "{edge:?}: {pill:?} around {expected}");
        }
    }

    #[test]
    fn neighbours_make_room_for_an_open_panel() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (2560.0, 1440.0), (1366.0, 768.0), (1080.0, 1920.0)] {
            for grown in [None, Some((Island::Pill, (456.0, 700.0))), Some((Island::Status, (384.0, 500.0)))] {
                let (mut ctx, st) = screen(w, h);
                let v = islands(&st, &sh, &mut ctx, grown);
                assert!(v.iter().any(|i| i.0 == Island::Pill));
                if let Some((i, s)) = grown {
                    let r = v.iter().find(|x| x.0 == i).unwrap().1;
                    assert_eq!((r.w, r.h), s);
                }
                for (i, r) in &v {
                    assert!(r.x >= 0.0 && r.right() <= w && r.y >= 0.0 && r.bottom() <= h, "{i:?} {r:?} on {w}x{h}");
                }
            }
        }
    }
    #[test]
    fn taskbar_alignment_respects_its_anchor_and_keeps_the_tray_clear() {
        use smooth_core::config::{Alignment, Bar};
        use Island::*;
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.order = vec![Pill, Apps, Disk, Network, Cpu, Memory, Ai, Tray, Status];
        for i in 0..11 {
            st.tasks.push(smooth_core::tasks::Task { id: format!("window{i}"), windows: vec![], pinned: true });
        }
        let mut icon = smooth_platform::tray::Icon::default();
        icon.pin_key = "app:chat:1".into();
        icon.image = Some(smooth_platform::image::Pixels { w: 1, h: 1, bgra: vec![255; 4] }.into());
        st.tray.push(icon);
        for w in [2560.0, 1920.0 / 0.88, 1920.0, 1366.0, 1080.0, 800.0, 640.0, 540.0] {
            ctx.w = w;
            for pinned in [false, true] {
                st.cfg.tray.align_right = pinned;
                for spacing in [Bar::SPACING_MIN, 8, Bar::SPACING_MAX] {
                    st.cfg.bar.spacing = spacing;
                    let gap = spacing as f32;
                    for (align, apps) in [(Alignment::Left, false), (Alignment::Center, false), (Alignment::Center, true), (Alignment::Right, false)] {
                        st.cfg.bar.alignment = align;
                        st.cfg.bar.center_apps = apps;
                        let v = islands(&st, &sh, &mut ctx, None);
                        let left = v[0].1.x;
                        let right = v.last().unwrap().1.right();
                        let last = v.iter().rev().find(|(i, _)| !pinned || !i.system()).unwrap().1.right();
                        let limit = if pinned { v.iter().find(|(i, _)| i.system()).unwrap().1.x - gap } else { w - MARGIN };
                        assert!(v.windows(2).all(|p| p[0].1.right() + gap <= p[1].1.x + 0.01), "{w} {align:?} {v:?}");
                        assert!(left >= MARGIN - 0.01 && right <= w - MARGIN + 0.01, "{w} {align:?} {v:?}");
                        if pinned {
                            assert!((right - w + MARGIN).abs() <= 0.01);
                        }
                        let center = if apps { v.iter().find(|(i, _)| *i == Apps).unwrap().1.cx() } else { (left + last) / 2.0 };
                        match align {
                            Alignment::Left => assert!((left - MARGIN).abs() <= 0.01),
                            Alignment::Right => assert!((last - limit).abs() <= 0.01),
                            Alignment::Center if center < w / 2.0 - 0.51 => assert!((last - limit).abs() <= 0.01),
                            Alignment::Center if center > w / 2.0 + 0.51 => assert!((left - MARGIN).abs() <= 0.01),
                            Alignment::Center => {}
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn popovers_clear_the_bar_on_both_edges() {
        let sh = shared();
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (800.0, 600.0), (540.0, 960.0)] {
            let (mut ctx, mut st) = screen(w, h);
            for edge in [Edge::Bottom, Edge::Top, Edge::Left, Edge::Right] {
                st.cfg.bar.edge = edge;
                let row = islands(&st, &sh, &mut ctx, None);
                for (_, from) in &row {
                    for size in [(640.0, 740.0), (800.0, 478.0), (384.0, 500.0)] {
                        let r = popover(&st, ctx, *from, size);
                        assert!(r.x >= MARGIN && r.right() <= w - MARGIN && r.y >= MARGIN && r.bottom() <= h - MARGIN, "{r:?} on {w}x{h} {edge:?}");
                        for (_, island) in &row {
                            match edge {
                                Edge::Bottom => assert!(r.bottom() + 10.0 <= island.y),
                                Edge::Top => assert!(r.y >= island.bottom() + 10.0),
                                Edge::Left => assert!(r.x >= island.right() + 10.0),
                                Edge::Right => assert!(r.right() + 10.0 <= island.x),
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn vertical_bars_stay_on_screen_and_clear_popovers_and_menus() {
        use smooth_core::config::{BarShape, Size};
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg = smooth_core::config::Config::first_run();
        st.tasks = (0..18).map(|id| smooth_core::tasks::Task { id: id.to_string(), windows: vec![id], pinned: false }).collect();
        for (width, height) in [(1280, 720), (1366, 768), (1920, 1080), (2560, 1440)] {
            for dpi in [1.0, 1.25, 1.5, 2.0] {
                let scale = dpi * Size::Normal.factor();
                ctx.w = width as f32 / scale;
                ctx.h = height as f32 / scale;
                for edge in [Edge::Left, Edge::Right] {
                    st.cfg.bar.edge = edge;
                    st.cfg.bar.geometry.shape = BarShape::Islands;
                    let col = islands(&st, &sh, &mut ctx, None);
                    assert!(col.iter().any(|(i, _)| *i == Island::Apps));
                    assert!(col.iter().any(|(i, _)| *i == Island::Status));
                    for (_, r) in &col {
                        assert!(r.x >= 0.0 && r.right() <= ctx.w + 0.01 && r.y >= MARGIN - 0.01 && r.bottom() <= ctx.h - MARGIN + 0.01, "{edge:?} {width}x{height}@{dpi}: {r:?}");
                    }
                    assert!(col.windows(2).all(|p| p[0].1.bottom() <= p[1].1.y + 0.01), "{edge:?} overlap: {col:?}");
                    let m = at(&st, ctx, if edge == Edge::Left { 12.0 } else { ctx.w - 12.0 }, 200.0, (220.0, 300.0));
                    assert!(m.x >= MARGIN && m.right() <= ctx.w - MARGIN && m.y >= MARGIN && m.bottom() <= ctx.h - MARGIN);
                    if edge == Edge::Left {
                        assert!(m.x >= strip(&st, ctx));
                    } else {
                        assert!(m.right() <= ctx.w - strip(&st, ctx));
                    }
                    st.cfg.bar.geometry.shape = BarShape::Divided;
                    let (r, lines) = rail(&st, ctx, &col);
                    assert_eq!(lines.len(), col.len().saturating_sub(1));
                    assert!(r.x >= 0.0 && r.right() <= ctx.w + 0.01);
                }
            }
        }
    }
    #[test]
    fn start_and_search_share_an_anchor() {
        let (ctx, mut st) = screen(1920.0, 1080.0);
        st.cfg.bar.magnify = false;
        let button = rect(902.0, 1033.0, 36.0, 32.0);
        for size in [(640.0, 615.0), (800.0, 478.0)] {
            let r = popover(&st, ctx, button, size);
            assert_eq!((r.w, r.h), size);
            assert_eq!(r.cx(), button.cx());
            assert_eq!(r.bottom(), ctx.h - MARGIN - bar::PILL_H - 10.0);
        }
    }
    #[test]
    fn a_full_bar_gives_up_widgets_before_apps() {
        let sh = shared();
        let mut st = screen(0.0, 0.0).1;
        st.cfg.tray.align_right = false;
        st.cfg.bar.order = Island::ALL.to_vec();
        for w in [1920.0, 1366.0, 1080.0, 800.0] {
            let mut ctx = screen(w, 900.0).0;
            let v = islands(&st, &sh, &mut ctx, None);
            for must in [Island::Pill, Island::Status, Island::Apps] {
                assert!(v.iter().any(|i| i.0 == must), "{must:?} on {w}");
            }
            let (first, last) = (v[0].1, v[v.len() - 1].1);
            assert!(first.x >= MARGIN && (first.x - (w - last.right())).abs() <= 1.0, "{first:?} {last:?} on {w}");
        }
    }
    #[test]
    fn panels_and_menus_stay_on_the_screen() {
        let (ctx, st) = screen(1366.0, 768.0);
        for x in [0.0, 700.0, 1366.0] {
            let r = above(&st, ctx, rect(x, 720.0, 40.0, 40.0), (400.0, 600.0), 10.0);
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.y >= MARGIN && r.bottom() < 720.0);
            let r = at(&st, ctx, x, 767.0, (200.0, 300.0));
            assert!(r.x >= MARGIN && r.right() <= ctx.w - MARGIN && r.bottom() <= ctx.h);
        }
    }

    #[test]
    fn secondary_apps_only_keeps_only_start_and_apps_on_secondary_screens() {
        let sh = shared();
        let (mut ctx, mut st) = screen(1920.0, 1080.0);
        let mk = |id, primary| smooth_platform::util::Monitor { id, name: format!("Screen {id}"), x: 0, y: 0, w: 1920, h: 1080, scale: 1.0, primary };
        st.displays = vec![crate::context::DisplayInfo::new(mk(1, true)), crate::context::DisplayInfo::new(mk(2, false))];
        st.main = 1;
        st.cfg.bar.all_screens = true;
        st.cfg.bar.secondary_apps_only = true;
        st.cfg.bar.geometry.height = 38;
        st.cfg.bar.geometry.shape = smooth_core::config::BarShape::Islands;
        st.cfg.bar.order = vec![Island::Pill, Island::Apps, Island::Cpu, Island::Memory, Island::Network, Island::Status];
        st.tasks = (0..5).map(|i| smooth_core::tasks::Task { id: i.to_string(), windows: vec![i], pinned: false }).collect();
        for &edge in Edge::ALL {
            st.cfg.bar.edge = edge;
            ctx.monitor = 1;
            let main_row = islands(&st, &sh, &mut ctx, None);
            assert!(main_row.iter().any(|(i, _)| *i == Island::Pill));
            assert!(main_row.iter().any(|(i, _)| *i == Island::Apps));
            assert!(main_row.iter().any(|(i, _)| *i == Island::Status));
            let main_strip = strip(&st, ctx);

            ctx.monitor = 2;
            let sec_row = islands(&st, &sh, &mut ctx, None);
            assert_eq!(sec_row.iter().map(|(i, _)| *i).collect::<Vec<_>>(), [Island::Apps]);
            assert_eq!(ctx.extra, 0);
            assert_eq!(ctx.wrapped, 0);
            let sec_strip = strip(&st, ctx);
            if edge.horizontal() {
                assert!(sec_strip < main_strip, "{edge:?}: {sec_strip} vs {main_strip}");
                assert_eq!(sec_strip, st.cfg.bar.height() + st.margin(2) + 4.0);
                assert_eq!(crate::overlay::grows_from(&st, 1, &crate::state::What::Start), Some(Island::Pill));
            }
            assert_eq!(crate::overlay::grows_from(&st, 2, &crate::state::What::Start), None);
        }
    }
}
