use super::{
    Author, Entry, Event, Flow, Image, Layout, Line, MessageText, Run, Span, Style, Treatment,
    medal,
};
use std::borrow::Cow;

// 先给金额和物品留位，昵称过长时按字素截断，徽章只用剩余宽度。
fn sender(line: &mut Line, author: Option<&Author>, body: &Run<'_>, end: f32) {
    let Some(author) = author.filter(|a| a.name_end == 0 && !a.username.is_empty()) else {
        return;
    };
    let name = if author.username.starts_with('@') {
        Cow::Borrowed(author.username.as_str())
    } else {
        Cow::Owned(format!("@{}", author.username))
    };
    if let Some(mut text) = body
        .bold(body.size)
        .fit(&name, end - line.width, true, false)
        .0
    {
        text.nickname = true;
        line.push(Span::Text(text), 0.);
        let gap = body.size * 0.3;
        if let Some(badge) = medal(author, body, end - line.width - gap) {
            line.push(badge, gap);
        }
    }
}

fn amount(body: &Run<'_>, value: &str, width: f32) -> Option<Span> {
    if value.is_empty() {
        return None;
    }
    let (mut text, used) = body.bold(body.size * 1.1).fit(value, width, true, false);
    if used < value.len() {
        text = body.bold(body.size * 0.8).fit(value, width, true, false).0;
    }
    text.map(Span::Amount)
}

// 只在这里把协议事件转为版式。图标追踪与排版使用同一份来源和奖励顺序。
#[derive(Clone, Copy)]
pub(super) enum Card<'a> {
    Paid(&'a str),
    Product {
        price: &'a str,
        count: u64,
        source: &'a str,
        icon: &'a str,
    },
}

impl<'a> Card<'a> {
    pub fn from_event(event: &'a Event) -> Option<Self> {
        match event {
            Event::PaidMessage(m) => Some(Self::Paid(&m.price)),
            Event::Membership(m) => Some(Self::Product {
                price: &m.price,
                count: 1,
                source: "",
                icon: &m.icon,
            }),
            Event::Gift(g) => {
                let item = g.item.as_ref()?;
                Some(Self::Product {
                    price: &g.price,
                    count: item.count,
                    source: "",
                    icon: &item.icon,
                })
            }
            Event::MysteryBox(b) => {
                let reward = b.reward.as_ref()?;
                Some(Self::Product {
                    price: &b.reward_value,
                    count: reward.count,
                    source: &b.r#box.as_ref()?.icon,
                    icon: &reward.icon,
                })
            }
            _ => None,
        }
    }

    pub fn icons(self) -> [&'a str; 2] {
        match self {
            Self::Paid(_) => ["", ""],
            Self::Product { source, icon, .. } => [source, icon],
        }
    }

    pub fn measure(
        self,
        mut body: Run<'_>,
        style: &Style,
        entry: Entry<'_>,
        width: f32,
        height: f32,
        mut image: impl FnMut(&str) -> Option<Image>,
    ) -> Option<Layout> {
        let q = &style.elegant;
        let metrics = Metrics::fit(&mut body, width, height, q.line_spacing)?;
        let treatment = match self {
            Self::Product { .. } => Treatment::Product,
            Self::Paid(_) => Treatment::PaidMessage,
        };
        let avatar_size = if entry.author.is_none() || metrics.width < 11. * body.size {
            0.
        } else if matches!(self, Self::Product { .. }) {
            (body.size * 2.1).round()
        } else {
            metrics.line_height
        };
        let indent = if avatar_size > 0. {
            avatar_size + metrics.gap
        } else {
            0.
        };
        let initial = entry
            .author
            .filter(|_| avatar_size > 0.)
            .map(|a| body.initial(a));
        let mut flow = Flow {
            body,
            lines: Vec::with_capacity(2),
            width: metrics.width,
            limit: metrics.available,
        };
        let mut title = Line {
            width: indent,
            ..Line::default()
        };
        let mut message = MessageText {
            text: entry.text,
            emotes: entry.emotes,
            image: &mut image,
        };
        let caption = match self {
            Self::Paid(price) => {
                let price = amount(&flow.body, price, (metrics.width - indent) * 0.55);
                let reserved = price.as_ref().map_or(0., |p| p.width() + metrics.gap);
                sender(
                    &mut title,
                    entry.author,
                    &flow.body,
                    metrics.width - reserved,
                );
                if let Some(price) = price {
                    title.push(
                        price,
                        if title.spans.is_empty() {
                            0.
                        } else {
                            metrics.gap
                        },
                    );
                }
                flow.lines.push(title);
                Caption::Below
            }
            Self::Product {
                price,
                count,
                icon,
                source,
            } => {
                let end =
                    metrics.place_items(&flow.body, &mut title, count, icon, source, message.image);
                sender(&mut title, entry.author, &flow.body, end);
                flow.lines.push(title);
                let mut second = Line {
                    width: indent,
                    ..Line::default()
                };
                if let Some(price) = amount(&flow.body, price, end - indent) {
                    second.push(price, 0.);
                }
                let includes_name = entry.author.is_some_and(|a| a.name_end > 0);
                metrics.caption(&mut flow, &mut message, second, end, indent, includes_name)
            }
        };
        if !matches!(caption, Caption::Placed) {
            let start = flow.lines.len();
            let indent = if matches!(caption, Caption::BesideItems) {
                indent
            } else {
                0.
            };
            flow.limit = flow.limit.min(start + q.max_lines);
            flow.newline();
            flow.inline(&mut message, 0..entry.text.len(), 0., false);
            flow.align(start, indent, &q.alignment);
        }
        let height =
            2. * metrics.inset + metrics.line_height + metrics.step * (flow.lines.len() - 1) as f32;
        Some(Layout {
            lines: flow.lines,
            line_height: metrics.line_height,
            treatment,
            inset: metrics.inset,
            step: metrics.step,
            avatar_size,
            initial,
            height,
        })
    }
}

enum Caption {
    Placed,
    Below,
    BesideItems,
}

struct Metrics {
    width: f32,
    inset: f32,
    line_height: f32,
    step: f32,
    gap: f32,
    available: usize,
}

impl Metrics {
    fn fit(body: &mut Run<'_>, width: f32, height: f32, spacing: f32) -> Option<Self> {
        // 用实际取整后的两行高度判断是否缩小。图片补齐时传回的是原卡片高度，
        // 不能再用近似行高反推字号，否则每次重排都会缩小文字。
        const INSET: f32 = 0.56;
        const LINE: f32 = 1.3;
        let mut size = body
            .size
            .min((width / 10.).floor())
            .min((height / (2. * (INSET + LINE))).ceil());
        while size >= 1. {
            let inset = (size * INSET).round();
            let line_height = (size * LINE).ceil();
            let room = height - 2. * inset;
            if room >= 2. * line_height {
                body.size = size;
                let step = line_height + spacing.min(room - 2. * line_height);
                let available = 1 + ((room - line_height + 0.01) / step).floor() as usize;
                return Some(Self {
                    width: width - 2. * inset,
                    inset,
                    line_height,
                    step,
                    gap: size * 0.58,
                    available,
                });
            }
            size -= 1.;
        }
        None
    }

    // 模板已含用户名时可直接占用标题行，否则正文紧跟金额。
    fn caption(
        &self,
        flow: &mut Flow<'_>,
        message: &mut MessageText<'_>,
        mut second: Line,
        end: f32,
        indent: f32,
        includes_name: bool,
    ) -> Caption {
        let gap = if !includes_name && !second.spans.is_empty() {
            self.gap
        } else {
            0.
        };
        if message.emotes.is_empty() {
            let target = if includes_name {
                &mut flow.lines[0]
            } else {
                &mut second
            };
            let (part, used) = flow
                .body
                .fit(message.text, end - target.width - gap, true, false);
            if used == message.text.len()
                && let Some(part) = part
            {
                target.push(Span::Text(part), gap);
                flow.lines.push(second);
                return Caption::Placed;
            }
        }
        // 没有独立昵称或金额时，空出的第二行留给长正文。
        if includes_name || second.spans.is_empty() {
            flow.lines[0].spans.append(&mut second.spans);
            flow.width = end - indent;
            return Caption::BesideItems;
        }
        flow.lines.push(second);
        if self.available > 2 {
            return Caption::Below;
        }
        flow.width = end;
        flow.inline(message, 0..message.text.len(), gap, false);
        Caption::Placed
    }

    // 图片尚未到达也按完整图标留位，避免加载后文本多折一行而被裁掉。
    fn place_items(
        &self,
        body: &Run<'_>,
        title: &mut Line,
        count: u64,
        icon: &str,
        source: &str,
        image: &mut dyn FnMut(&str) -> Option<Image>,
    ) -> f32 {
        let mut end = self.width;
        if count > 1 || !icon.is_empty() {
            let width = (end - title.width) / 2.;
            let side = if icon.is_empty() {
                0.
            } else {
                (self.line_height + self.step).min(if count > 1 { width / 2. } else { width })
            };
            let gap = if count > 1 && side > 0. {
                body.size * 0.4
            } else {
                0.
            };
            let picture = if icon.is_empty() { None } else { image(icon) };
            let text = if count > 1 {
                let label = if picture.is_some() {
                    format!("{count} ×")
                } else {
                    format!("× {count}")
                };
                body.bold(body.size)
                    .fit(&label, width - side - gap, true, false)
                    .0
            } else {
                None
            };
            let item = Span::Product {
                text,
                image: picture,
                side,
                gap,
            };
            end -= item.width();
            title.spans.push((end, item));
            end -= self.gap;
        }
        // 极窄窗口优先保留奖励和正文中的来源名称。
        if !source.is_empty() && end - title.width >= 9. * body.size {
            end -= self.line_height;
            if let Some(icon) = image(source) {
                title.spans.push((
                    end,
                    Span::Product {
                        text: None,
                        image: Some(icon),
                        side: self.line_height,
                        gap: 0.,
                    },
                ));
            }
            end -= self.gap;
        }
        end
    }
}
