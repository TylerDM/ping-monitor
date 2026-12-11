//! The latency / packet-loss chart on the Stats tab: WinUI shapes on a
//! `Canvas`, in theme colours, so it follows light and dark mode.

use crate::history::{self, Sample};
use crate::window::caption;
use std::time::{Duration, Instant};
use windows_reactor::*;

const LATENCY: ThemeBrush = ThemeBrush::Accent;
const LOSS: ThemeBrush = ThemeBrush::SystemCritical;
const GRID: ThemeBrush = ThemeBrush::CardStroke;

/// Room for the axis labels around the plot, in DIPs.
const LEFT: f64 = 48.0;
const RIGHT: f64 = 44.0;
const TOP: f64 = 8.0;
const BOTTOM: f64 = 24.0;
/// Caption text is about this tall; labels are centred on their lines.
const LABEL_HEIGHT: f64 = 16.0;
/// One chart point per this many DIPs of width.
const DIPS_PER_POINT: f64 = 2.0;

/// Rounds `value` up to 1, 2, 2.5 or 5 times a power of ten.
fn nice_ceil(value: f32) -> f32 {
    let magnitude = 10f32.powf(value.max(f32::MIN_POSITIVE).log10().floor());
    [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .map(|m| m * magnitude)
        .find(|&step| step >= value)
        .unwrap_or(10.0 * magnitude)
}

/// The key above the chart.
pub fn legend() -> View {
    let item = |brush: ThemeBrush, label: String| -> View {
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                Rectangle::new()
                    .width(16.0)
                    .height(3.0)
                    .fill(brush)
                    .vertical_alignment(VerticalAlignment::Center),
                caption(&label),
            ))
            .into()
    };
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(20.0)
        .children((
            item(LATENCY, "Latency (ms)".into()),
            item(
                LOSS,
                format!("Packet loss (%, last {} pings)", history::LOSS_WINDOW),
            ),
        ))
        .into()
}

fn line(from: (f64, f64), to: (f64, f64), brush: ThemeBrush, thickness: f64) -> View {
    Line::new()
        .x1(from.0)
        .y1(from.1)
        .x2(to.0)
        .y2(to.1)
        .stroke(brush)
        .stroke_thickness(thickness)
        .into()
}

/// A label `width` wide whose left edge is at `x` and whose middle is at `y`.
fn label(text: &str, x: f64, y: f64, width: f64, alignment: TextAlignment) -> TextBlock {
    caption(text)
        .text_wrapping(TextWrapping::NoWrap)
        .text_alignment(alignment)
        .width(width)
        .canvas_left(x)
        .canvas_top(y - LABEL_HEIGHT / 2.0)
}

/// Joins consecutive points with segments; a lone point becomes a dot.
fn polyline(points: &[(f64, f64)], brush: ThemeBrush, thickness: f64, out: &mut Vec<View>) {
    if let [(x, y)] = points {
        let r = thickness * 1.2;
        out.push(
            Ellipse::new()
                .width(2.0 * r)
                .height(2.0 * r)
                .fill(brush)
                .canvas_left(x - r)
                .canvas_top(y - r)
                .into(),
        );
        return;
    }
    out.extend(
        points
            .windows(2)
            .map(|pair| line(pair[0], pair[1], brush, thickness)),
    );
}

/// The chart, `width` × `height` DIPs, with the time axis ending now.
pub fn view(samples: &[Sample], width: f64, height: f64) -> View {
    let canvas = Canvas::new().width(width).height(height);
    let (left, right, top, bottom) = (LEFT, width - RIGHT, TOP, height - BOTTOM);
    let (plot_w, plot_h) = (right - left, bottom - top);
    if plot_w < 10.0 || plot_h < 10.0 {
        return canvas.into();
    }
    let mut children: Vec<View> = Vec::new();

    let points = history::downsample(samples, (plot_w / DIPS_PER_POINT) as usize);
    let max_ms = points.iter().filter_map(|p| p.rtt_ms).fold(0.0, f32::max);
    // Four grid divisions, so the 0/25/50/75/100% loss axis shares the lines.
    let step = nice_ceil((max_ms * 1.05).max(20.0) / 4.0);
    let y_max = f64::from(step * 4.0);
    for i in 0..=4 {
        let y = (bottom - plot_h * f64::from(i) / 4.0).round();
        children.push(line((left, y), (right, y), GRID, 1.0));
        children.push(
            label(
                &format!("{}", step * i as f32),
                0.0,
                y,
                left - 8.0,
                TextAlignment::Right,
            )
            .foreground(LATENCY)
            .into(),
        );
        children.push(
            label(
                &format!("{}%", 25 * i),
                right + 8.0,
                y,
                RIGHT - 8.0,
                TextAlignment::Left,
            )
            .foreground(LOSS)
            .into(),
        );
    }

    let Some(first) = samples.first() else {
        children.push(
            label(
                "Waiting for the first ping…",
                left,
                top + plot_h / 2.0,
                plot_w,
                TextAlignment::Center,
            )
            .into(),
        );
        return canvas.children(children).into();
    };

    // Time axis: from the oldest sample (at least a minute ago) to now.
    let now = Instant::now();
    let span = now.duration_since(first.at).max(Duration::from_secs(60));
    let span_secs = span.as_secs_f64();
    let x_of = |at: Instant| right - plot_w * now.duration_since(at).as_secs_f64() / span_secs;
    let tick = [1u64, 2, 5, 10, 15, 30, 60, 120, 180, 240]
        .into_iter()
        .find(|&minutes| span.as_secs() / (minutes * 60) <= 6)
        .unwrap_or(240);
    const TIME_LABEL_WIDTH: f64 = 64.0;
    let mut minutes_ago = 0;
    while minutes_ago * 60 <= span.as_secs() {
        let x = (right - plot_w * (minutes_ago * 60) as f64 / span_secs).round();
        if minutes_ago > 0 {
            children.push(line((x, top), (x, bottom), GRID, 1.0));
        }
        let text = match minutes_ago {
            0 => "now".to_string(),
            m if m % 60 == 0 => format!("-{} h", m / 60),
            m => format!("-{m} min"),
        };
        // Centred under its line, but kept inside the plot's width.
        let (x, alignment) = if minutes_ago == 0 {
            (right - TIME_LABEL_WIDTH, TextAlignment::Right)
        } else {
            (
                (x - TIME_LABEL_WIDTH / 2.0).max(left),
                TextAlignment::Center,
            )
        };
        children.push(
            label(
                &text,
                x,
                bottom + 4.0 + LABEL_HEIGHT / 2.0,
                TIME_LABEL_WIDTH,
                alignment,
            )
            .into(),
        );
        minutes_ago += tick;
    }

    let y_ms = |ms: f32| bottom - plot_h * (f64::from(ms) / y_max).min(1.0);
    let y_pct = |pct: f32| bottom - plot_h * f64::from(pct) / 100.0;

    // Loss underneath, latency on top.
    let loss: Vec<(f64, f64)> = points
        .iter()
        .map(|point| (x_of(point.at), y_pct(point.loss_pct)))
        .collect();
    polyline(&loss, LOSS, 1.5, &mut children);

    // Latency, broken wherever every ping was lost.
    for run in points.split(|point| point.rtt_ms.is_none()) {
        let latency: Vec<(f64, f64)> = run
            .iter()
            .filter_map(|point| Some((x_of(point.at), y_ms(point.rtt_ms?))))
            .collect();
        if !latency.is_empty() {
            polyline(&latency, LATENCY, 2.0, &mut children);
        }
    }

    canvas.children(children).into()
}

#[cfg(test)]
mod tests {
    use super::nice_ceil;

    #[test]
    fn grid_steps_are_round_numbers() {
        assert_eq!(nice_ceil(5.0), 5.0);
        assert_eq!(nice_ceil(5.1), 10.0);
        assert_eq!(nice_ceil(21.0), 25.0);
        assert_eq!(nice_ceil(130.0), 200.0);
    }
}
