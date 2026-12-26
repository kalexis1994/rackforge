//! Signal flows down to the output bus. A return at the right closes the feedback path.
use super::{Align, Area, Canvas, Face, Panel, PluginHome, Role};
use crate::small::instrument_panel::fm::{Route, State};

struct RoutingGrid {
    lane: [usize; 6],
    rank: [usize; 6],
    columns: usize,
    rows: usize,
}

impl RoutingGrid {
    fn new(route: Route) -> Self {
        let inputs = route.modulators;
        let mut rank = [0; 6];
        let mut targets = [0u8; 6];
        for (receiver, mask) in inputs.iter().enumerate() {
            for source in receiver + 1..6 {
                if mask & (1 << source) != 0 {
                    rank[source] = rank[source].max(rank[receiver] + 1);
                    targets[source] |= 1 << receiver;
                }
            }
        }
        // Reserve one column per independent branch. Half-columns let a shared
        // source sit exactly between an even number of destinations.
        let shared = targets
            .iter()
            .enumerate()
            .fold(0u8, |mask, (i, destinations)| {
                if destinations.count_ones() > 1 {
                    mask | (1 << i)
                } else {
                    mask
                }
            });
        let mut lane = [0; 6];
        let mut columns = 0;
        for i in 0..6 {
            if targets[i].count_ones() > 1 {
                lane[i] = center(&lane, targets[i]);
            } else if inputs[i] == 0 || inputs[i] & shared != 0 {
                lane[i] = columns * 2;
                columns += 1;
            }
        }
        for i in (0..6).rev() {
            if inputs[i] != 0 && inputs[i] & shared == 0 {
                lane[i] = center(&lane, inputs[i]);
            }
        }
        Self {
            lane,
            rank,
            columns: columns.max(1),
            rows: rank.into_iter().max().unwrap() + 1,
        }
    }
}

fn center(lanes: &[usize; 6], mask: u8) -> usize {
    let branches = (0..6).filter(|i| mask & (1 << i) != 0).map(|i| lanes[i]);
    (branches.clone().min().unwrap() + branches.max().unwrap()) / 2
}

impl Canvas {
    pub(super) fn fm_panel(&mut self, home: &PluginHome, panel: &Panel, state: State) {
        let (width, height, top) = (self.grid.width, self.grid.body, self.grid.top);
        let split = width * 62 / 100;
        let grid = RoutingGrid::new(state.route);
        let pitch = (split - 6) / grid.columns;
        let step = ((height - 4) / grid.rows).min(height / 2);
        let half = ((pitch.saturating_sub(6)) / 2).min(step / 2).clamp(3, 14);
        let radius = ((step - 3) / 2).clamp(3, 9);
        let x = grid.lane.map(|lane| 1 + (lane + 1) * pitch / 2);
        let bus = top + height - 2;
        let bottom = bus - radius - (height / 16).clamp(2, 5);
        let y = grid.rank.map(|rank| bottom - step * rank);
        let mut left = split;
        let mut right = 0;
        self.ink = Role::Brand;
        for (receiver, mask) in state.route.modulators.iter().enumerate() {
            if grid.rank[receiver] == 0 {
                left = left.min(x[receiver]);
                right = right.max(x[receiver]);
                self.fill(x[receiver], bottom, 1, bus - bottom + 1);
            }
            for source in receiver + 1..6 {
                if mask & (1 << source) == 0 {
                    continue;
                }
                let joint = y[receiver] - step / 2;
                self.fill(x[source], y[source], 1, joint - y[source] + 1);
                self.fill(
                    x[source].min(x[receiver]),
                    joint,
                    x[source].abs_diff(x[receiver]) + 1,
                    1,
                );
                self.fill(x[receiver], joint, 1, y[receiver] - joint + 1);
            }
        }
        self.fill(left.saturating_sub(3), bus, right - left + 7, 1);
        let [from, to] = state.route.feedback;
        let edge = x[from].max(x[to]) + half + 3;
        self.ink = if state.feedback > 0 {
            Role::Peak
        } else {
            Role::Rule
        };
        let start = y[from] + radius - 1;
        let end = y[to] - radius + 1;
        self.fill(x[from], start, edge - x[from] + 1, 1);
        self.fill(edge, end.min(start), 1, start.abs_diff(end) + 1);
        self.fill(x[to], end, edge - x[to] + 1, 1);
        for i in 0..6 {
            let carrier = grid.rank[i] == 0;
            let active = panel.levels[i].at(1) != 0;
            let color = if !active {
                Role::Disabled
            } else if carrier {
                Role::Value
            } else {
                Role::Brand
            };
            let node = Area {
                x: x[i] - half,
                y: y[i] - radius,
                width: half * 2 + 1,
                height: radius * 2 + 1,
            };
            self.ink = color;
            self.fill(node.x, node.y, node.width, node.height);
            if !carrier || !active {
                self.ink = Role::Face;
                self.fill(node.x + 1, node.y + 1, node.width - 2, node.height - 2);
                // Leave breathing room around a five-pixel digit on four-rank displays.
                if radius == 3 {
                    self.fill(x[i] - 2, node.y, 5, 1);
                    self.fill(x[i] - 2, node.y + node.height - 1, 5, 1);
                }
            }
            let ink = if active && carrier {
                Role::OnFocus
            } else {
                color
            };
            let digit = (i + 1).to_string();
            if radius >= 5 && self.viewport.spacious() {
                self.typeset(
                    Area {
                        y: node.y + 1,
                        height: node.height - 2,
                        ..node
                    },
                    &digit,
                    Face::Title,
                    ink,
                    Align::Center,
                );
            } else {
                self.ink = ink;
                self.condensed_text(x[i] - 1, y[i] - 2, &digit);
            }
            if !active {
                self.ink = Role::Disabled;
                self.fill(node.x, y[i], node.width, 1);
            }
            if i == home.selected {
                self.ink = Role::Edit;
                self.fill(node.x - 2, y[i] - 1, 1, 3);
                self.fill(node.x - 1, y[i], 1, 1);
            }
        }
        let tile = &home.tiles[home.selected];
        let labels = [
            format!("ALG {:02}", state.algorithm),
            format!("{} {}", tile.label, tile.value),
            format!("FB {}/7", state.feedback),
        ];
        let line = (height - 4) / 3;
        for (i, label) in labels.iter().enumerate() {
            let area = Area {
                x: split + 1,
                width: width - split - 2,
                y: top + i * line,
                height: line,
            };
            self.ink = if i == 0 { Role::Value } else { Role::Strip };
            self.fill(area.x, area.y, area.width, area.height);
            let ink = [Role::OnFocus, Role::Label, Role::Secondary][i];
            if self.viewport.spacious() {
                let cap = (line * 2 / 3).min(20);
                self.typeset(
                    Area {
                        y: area.y + (line - cap) / 2,
                        height: cap,
                        ..area
                    },
                    label,
                    Face::Title,
                    ink,
                    Align::Center,
                );
            } else {
                self.ink = ink;
                if label.len() * 6 <= area.width {
                    self.text(
                        area.x + (area.width + 1 - label.len() * 6) / 2,
                        area.y + (line - 7) / 2,
                        label,
                        label.len(),
                        1,
                    );
                } else {
                    self.condensed_text(area.x + 2, area.y + (line - 5) / 2, label);
                }
            }
        }
        for i in 0..7 {
            let stride = (width - split - 2) / 7;
            self.ink = if i < state.feedback {
                Role::Peak
            } else {
                Role::Track
            };
            self.fill(
                split + (width - split - 7 * stride) / 2 + i * stride,
                top + 3 * line,
                stride - 1,
                height - 3 * line - 1,
            );
        }
    }
}
