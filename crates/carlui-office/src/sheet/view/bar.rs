//! Bu modül "tablonun araç çubuğu, durum satırı ve komutları" sorununu
//! çözüyor.

use super::*;

impl SheetView {
    pub(in crate::sheet) fn on_toolbar(&mut self, p: &mut Painter<Act>, r: R) {
        let look = self.act_look();
        let y = r.y;
        let mut x = r.x;
        x += ui::tool(p, x, y, '\u{E8DD}', Act::View(Cmd::Bold), look.bold);
        x += ui::tool(p, x, y, '\u{E8DB}', Act::View(Cmd::Italic), look.italic);
        x += ui::sep(p, x, y);
        x += ui::tool(p, x, y, '\u{E8E4}', Act::View(Cmd::Align(PAlign::Left)), look.align == 1);
        x += ui::tool(p, x, y, '\u{E8E3}', Act::View(Cmd::Align(PAlign::Center)), look.align == 2);
        x += ui::tool(p, x, y, '\u{E8E2}', Act::View(Cmd::Align(PAlign::Right)), look.align == 3);
        x += ui::sep(p, x, y);
        x += ui::tool(p, x, y, '\u{E790}', Act::View(Cmd::ColorMenu), false);
        x += ui::sep(p, x, y);
        let label = self.fmt_label();
        x += ui::dropdown(p, x, y, 124.0, label, Act::View(Cmd::More));
        x += ui::tool_text(p, x, y, "%", Act::View(Cmd::NumFmt(3)), false, true);
        x += ui::tool_text(p, x, y, ",00", Act::View(Cmd::NumFmt(1)), false, false);
        x += ui::sep(p, x, y);
        x += ui::tool_text(p, x, y, "Σ", Act::View(Cmd::Tool(tools::SUM)), false, true);
        x += ui::tool(p, x, y, '\u{E8CB}', Act::View(Cmd::Tool(tools::SORT)), false);
        let filtered = self.pane().is_some_and(|p| p.filter.is_some());
        x += ui::tool(p, x, y, '\u{E71C}', Act::View(Cmd::Tool(tools::FILTER)), filtered);
        x += ui::tool(p, x, y, '\u{E840}', Act::View(Cmd::Tool(tools::FREEZE)), self.frozen() != (0, 0));
        x += ui::tool(p, x, y, '\u{E81E}', Act::View(Cmd::Tool(tools::CF)), !self.book.sheets[self.sh].cf.is_empty());
        x += ui::tool(p, x, y, '\u{E9D2}', Act::View(Cmd::Tool(tools::CHART)), self.chart.is_some_and(|(s, _)| s == self.sh));
        x += ui::tool(p, x, y, '\u{E73A}', Act::View(Cmd::Tool(tools::DATA)), !self.book.sheets[self.sh].valid.is_empty());
        x += ui::tool(p, x, y, '\u{E7C3}', Act::View(Cmd::Tool(tools::PAGE)), false);
        let _ = ui::tool(p, x, y, '\u{E721}', Act::View(Cmd::Tool(tools::FIND)), self.find.is_some());
    }

    pub(in crate::sheet) fn on_status(&self) -> String {
        let (a, b) = self.sel_used();
        let mut out = String::new();
        if self.edit.is_some() {
            out.push_str(t!("Düzenle", "Edit"));
        } else if a != b {
            let (mut sum, mut nums, mut count) = (0.0, 0u32, 0u32);
            for ((_, c), cell) in self.book.sheets[self.sh].cells.range((a.0, 0)..=(b.0, u32::MAX)) {
                if *c < a.1 || *c > b.1 || cell.v == Val::Empty {
                    continue;
                }
                count += 1;
                if let Val::Num(n) = cell.v {
                    sum += n;
                    nums += 1;
                }
            }
            if nums > 0 {
                out.push_str(&format!("{}: {}    ", t!("Ortalama", "Average"), general(sum / nums as f64)));
            }
            out.push_str(&format!("{}: {count}", t!("Sayı", "Count")));
            if nums > 0 {
                out.push_str(&format!("    {}: {}", t!("Toplam", "Sum"), general(sum)));
            }
        } else {
            out.push_str(t!("Hazır", "Ready"));
        }
        if (self.zoom - 1.0).abs() > 0.01 {
            out.push_str(&format!("    {}%", (self.zoom * 100.0).round()));
        }
        out
    }

    pub(in crate::sheet) fn on_cmd(&mut self, c: Cmd) {
        if self.rename.is_some() && !matches!(c, Cmd::TabMenu(_)) {
            self.finish_rename();
        }
        match c {
            Cmd::Bold => {
                let on = !self.act_look().bold;
                self.restyle(None, move |l| l.bold = on);
            }
            Cmd::Italic => {
                let on = !self.act_look().italic;
                self.restyle(None, move |l| l.italic = on);
            }
            Cmd::Align(a) => {
                let v = match a {
                    PAlign::Left => 1,
                    PAlign::Center => 2,
                    PAlign::Right => 3,
                    PAlign::Justify => 0,
                };
                let v = if self.act_look().align == v { 0 } else { v };
                self.restyle(None, move |l| l.align = v);
            }
            Cmd::Color(c) => self.restyle(None, move |l| l.fill = Some(c)),
            Cmd::ColorMenu => self.color_menu(),
            Cmd::NumFmt(n) => self.num_fmt(n),
            Cmd::More => self.fmt_menu(),
            Cmd::Undo => self.history(false),
            Cmd::Redo => self.history(true),
            Cmd::Zoom(d) => self.zoom = (self.zoom + d as f32 * 0.1).clamp(0.5, 2.5),
            Cmd::Pick(i) => self.pick(i),
            Cmd::Add => self.cmd_add_sheet(),
            Cmd::Tool(id) => self.tool(id),
            Cmd::TabMenu(i) => {
                self.finish_rename();
                self.tab_menu(i);
            }
            _ => {}
        }
    }
}
