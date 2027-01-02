use style::logical_geometry::WritingMode;
use style::properties::ComputedValues;
use style::values::computed::length_percentage::{CalcLengthPercentage, Unpacked};
use style::values::computed::{Float, Inset, Length, LengthPercentage, Margin, MaxSize, Overflow, PositionProperty, Size};
use style::values::generics::grid::{GridTemplateComponent, RepeatCount, TrackBreadth, TrackListValue, TrackSize};
use style::values::generics::length::{GenericLengthPercentageOrNormal, GenericMargin, GenericMaxSize, GenericSize};
use style::values::generics::position::GenericInset;
use style::values::specified::align::AlignFlags;
use style::values::specified::box_::{DisplayInside, DisplayOutside};
use style::values::specified::position::GridTemplateAreas;
use taffy::prelude::*;
use taffy::style::Direction;
use taffy::style::{AlignContentKeyword, AlignItemsKeyword, AlignmentSafety, Clear, Float as Side, GridTemplateRepetition, MaxTrackSizingFunction, MinTrackSizingFunction, TextAlign, TrackSizingFunction};

// Taffy gives this back to `calc` when it knows how wide the box around is.
fn ptr(c: &CalcLengthPercentage) -> *const () {
    std::ptr::from_ref(c).cast()
}

// SAFETY: every pointer Taffy has comes from `ptr`, for a style that its box keeps.
pub unsafe fn calc(p: *const (), basis: f32) -> f32 {
    under(unsafe { &*p.cast::<CalcLengthPercentage>() }.resolve(Length::new(basis)).px())
}

// A hair less for one that isn't exact, or parts that make up a whole could come out as more than it.
fn under(v: f32) -> f32 {
    if (v * 64.0).fract() == 0.0 { v } else { v - v.abs() * 1e-6 }
}

fn lp(v: &LengthPercentage) -> taffy::style::LengthPercentage {
    match v.unpack() {
        Unpacked::Length(l) => taffy::style::LengthPercentage::length(l.px()),
        Unpacked::Percentage(p) => taffy::style::LengthPercentage::percent(under(p.0)),
        Unpacked::Calc(c) => taffy::style::LengthPercentage::calc(ptr(c)),
    }
}

fn size(v: &Size) -> Dimension {
    match v {
        GenericSize::LengthPercentage(v) => lp(&v.0).into(),
        GenericSize::MaxContent => Dimension::max_content(),
        GenericSize::MinContent => Dimension::min_content(),
        GenericSize::FitContent => Dimension::fit_content(),
        GenericSize::WebkitFillAvailable | GenericSize::Stretch => Dimension::stretch(),
        _ => Dimension::auto(),
    }
}

// shortcut: Taffy only takes lengths for the smallest and the biggest, so min-content and the others count as none.
fn least(v: &Size) -> LengthPercentageAuto {
    match v {
        GenericSize::LengthPercentage(v) => lp(&v.0).into(),
        _ => LengthPercentageAuto::auto(),
    }
}

fn most(v: &MaxSize) -> LengthPercentageAuto {
    match v {
        GenericMaxSize::LengthPercentage(v) => lp(&v.0).into(),
        _ => LengthPercentageAuto::auto(),
    }
}

fn margin(v: &Margin) -> LengthPercentageAuto {
    match v {
        GenericMargin::LengthPercentage(v) => lp(v).into(),
        _ => LengthPercentageAuto::auto(),
    }
}

fn inset(v: &Inset) -> LengthPercentageAuto {
    match v {
        GenericInset::LengthPercentage(v) => lp(v).into(),
        _ => LengthPercentageAuto::auto(),
    }
}

fn safety(f: AlignFlags) -> AlignmentSafety {
    match f.flags() {
        f if f.contains(AlignFlags::SAFE) => AlignmentSafety::Safe,
        f if f.contains(AlignFlags::UNSAFE) => AlignmentSafety::Unsafe,
        _ => AlignmentSafety::Default,
    }
}

// None for `auto`, which is the container's.
fn items(f: AlignFlags) -> Option<AlignItems> {
    use AlignItemsKeyword as K;
    let keyword = match f.value() {
        AlignFlags::AUTO => return None,
        AlignFlags::START | AlignFlags::LEFT => K::Start,
        AlignFlags::END | AlignFlags::RIGHT => K::End,
        AlignFlags::FLEX_START => K::FlexStart,
        AlignFlags::FLEX_END => K::FlexEnd,
        AlignFlags::SELF_START => K::SelfStart,
        AlignFlags::SELF_END => K::SelfEnd,
        AlignFlags::CENTER => K::Center,
        AlignFlags::BASELINE | AlignFlags::LAST_BASELINE => K::Baseline,
        AlignFlags::STRETCH => K::Stretch,
        _ => K::Normal,
    };
    Some(AlignItems { keyword, safety: safety(f) })
}

fn content(f: AlignFlags) -> AlignContent {
    use AlignContentKeyword as K;
    let keyword = match f.value() {
        AlignFlags::START | AlignFlags::LEFT => K::Start,
        AlignFlags::END | AlignFlags::RIGHT => K::End,
        AlignFlags::FLEX_START => K::FlexStart,
        AlignFlags::FLEX_END => K::FlexEnd,
        AlignFlags::CENTER => K::Center,
        AlignFlags::STRETCH => K::Stretch,
        AlignFlags::SPACE_BETWEEN => K::SpaceBetween,
        AlignFlags::SPACE_AROUND => K::SpaceAround,
        AlignFlags::SPACE_EVENLY => K::SpaceEvenly,
        _ => K::Normal,
    };
    AlignContent { keyword, safety: safety(f) }
}

type Breadth = TrackBreadth<LengthPercentage>;

fn track_min(b: &Breadth) -> MinTrackSizingFunction {
    match b {
        TrackBreadth::Breadth(v) => lp(v).into(),
        TrackBreadth::MinContent => MinTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MinTrackSizingFunction::max_content(),
        _ => MinTrackSizingFunction::auto(),
    }
}

fn track_max(b: &Breadth) -> MaxTrackSizingFunction {
    match b {
        TrackBreadth::Breadth(v) => lp(v).into(),
        TrackBreadth::Flex(f) => MaxTrackSizingFunction::fr(f.0),
        TrackBreadth::MinContent => MaxTrackSizingFunction::min_content(),
        TrackBreadth::MaxContent => MaxTrackSizingFunction::max_content(),
        TrackBreadth::Auto => MaxTrackSizingFunction::auto(),
    }
}

fn track(t: &TrackSize<LengthPercentage>) -> TrackSizingFunction {
    match t {
        TrackSize::Breadth(b) => TrackSizingFunction { min: track_min(b), max: track_max(b) },
        TrackSize::Minmax(a, b) => TrackSizingFunction { min: track_min(a), max: track_max(b) },
        TrackSize::FitContent(TrackBreadth::Breadth(v)) => TrackSizingFunction { min: MinTrackSizingFunction::auto(), max: MaxTrackSizingFunction::fit_content(lp(v)) },
        TrackSize::FitContent(_) => TrackSizingFunction { min: MinTrackSizingFunction::auto(), max: MaxTrackSizingFunction::auto() },
    }
}

type Tracks = (Vec<taffy::style::GridTemplateComponent<String>>, Vec<Vec<String>>);

fn tracks(t: &GridTemplateComponent<LengthPercentage, i32>) -> Tracks {
    let GridTemplateComponent::TrackList(list) = t else { return Default::default() };
    let names = |l: &[style::values::CustomIdent]| l.iter().map(|n| n.0.to_string()).collect::<Vec<_>>();
    let all = list.values.iter().map(|v| match v {
        TrackListValue::TrackSize(t) => taffy::style::GridTemplateComponent::Single(track(t)),
        TrackListValue::TrackRepeat(r) => taffy::style::GridTemplateComponent::Repeat(GridTemplateRepetition {
            count: match r.count {
                RepeatCount::Number(n) => RepetitionCount::Count(n.clamp(1, 10_000) as u16),
                RepeatCount::AutoFill => RepetitionCount::AutoFill,
                RepeatCount::AutoFit => RepetitionCount::AutoFit,
            },
            tracks: r.track_sizes.iter().map(track).collect(),
            line_names: r.line_names.iter().map(|l| names(l)).collect(),
        }),
    });
    (all.collect(), list.line_names.iter().map(|l| names(l)).collect())
}

fn place(l: &style::values::computed::GridLine) -> GridPlacement<String> {
    let name = l.ident.0.to_string();
    match (l.is_span, name.is_empty(), l.line_num) {
        (true, true, n) => GridPlacement::Span(n.clamp(1, 10_000) as u16),
        (true, false, n) => GridPlacement::NamedSpan(name, n.clamp(1, 10_000) as u16),
        (false, true, 0) => GridPlacement::Auto,
        (false, true, n) => line(n.clamp(-10_000, 10_000) as i16),
        (false, false, n) => GridPlacement::NamedLine(name, n.clamp(-10_000, 10_000) as i16),
    }
}

fn gap(v: &style::values::generics::length::GenericLengthPercentageOrNormal<style::values::computed::NonNegativeLengthPercentage>) -> taffy::style::LengthPercentage {
    match v {
        GenericLengthPercentageOrNormal::LengthPercentage(v) => lp(&v.0),
        GenericLengthPercentageOrNormal::Normal => taffy::style::LengthPercentage::length(0.0),
    }
}

fn overflow(o: Overflow) -> taffy::style::Overflow {
    match o {
        Overflow::Visible => taffy::style::Overflow::Visible,
        Overflow::Clip => taffy::style::Overflow::Clip,
        Overflow::Hidden => taffy::style::Overflow::Hidden,
        Overflow::Scroll | Overflow::Auto => taffy::style::Overflow::Scroll,
    }
}

// Top, right, bottom and left. A border that isn't drawn has a width too, and takes no room.
pub fn edges(s: &ComputedValues) -> [f32; 4] {
    let b = s.get_border();
    let one = |w: &style::values::computed::BorderSideWidth, s: style::values::computed::BorderStyle| if s.none_or_hidden() { 0.0 } else { w.0.to_f32_px() };
    [
        one(&b.border_top_width, b.border_top_style),
        one(&b.border_right_width, b.border_right_style),
        one(&b.border_bottom_width, b.border_bottom_style),
        one(&b.border_left_width, b.border_left_style),
    ]
}

pub fn padding_top(s: &ComputedValues) -> taffy::style::LengthPercentage {
    lp(&s.get_padding().padding_top.0)
}

// The same style in the words of the layout.
pub fn of(s: &ComputedValues) -> Style {
    let (b, p, m, pad) = (s.get_box(), s.get_position(), s.get_margin(), s.get_padding());
    let [top, right, bottom, left] = edges(s).map(taffy::style::LengthPercentage::length);
    let rtl = s.writing_mode.contains(WritingMode::RTL);
    let (columns, column_names) = tracks(&p.grid_template_columns);
    let (rows, row_names) = tracks(&p.grid_template_rows);
    let float = match b.float {
        Float::None => Side::None,
        Float::Right | Float::InlineEnd => Side::Right,
        _ => Side::Left,
    };
    let position = match b.position {
        PositionProperty::Static => Position::Static,
        PositionProperty::Relative => Position::Relative,
        PositionProperty::Absolute => Position::Absolute,
        PositionProperty::Fixed => Position::Fixed,
        PositionProperty::Sticky => Position::Relative,
    };
    let sticky = b.position == PositionProperty::Sticky;
    let scrolls = b.overflow_x.is_scrollable() || b.overflow_y.is_scrollable();
    use style::values::specified::text::TextAlignKeyword as T;
    Style {
        display: match b.display.inside() {
            DisplayInside::None => Display::None,
            DisplayInside::Flex => Display::Flex,
            DisplayInside::Grid => Display::Grid,
            DisplayInside::FlowRoot => Display::FlowRoot,
            _ if scrolls || crate::columns::has(s) || float != Side::None || position.is_out_of_flow() || b.display.outside() == DisplayOutside::Inline => Display::FlowRoot,
            _ => Display::Block,
        },
        item_is_table: b.display.inside() == DisplayInside::Table,
        box_sizing: if p.box_sizing == style::computed_values::box_sizing::T::BorderBox { BoxSizing::BorderBox } else { BoxSizing::ContentBox },
        direction: if rtl { Direction::Rtl } else { Direction::Ltr },
        overflow: taffy::geometry::Point { x: overflow(b.overflow_x), y: overflow(b.overflow_y) },
        float,
        clear: match b.clear {
            style::values::computed::Clear::None => Clear::None,
            style::values::computed::Clear::Both => Clear::Both,
            style::values::computed::Clear::Right | style::values::computed::Clear::InlineEnd => Clear::Right,
            _ => Clear::Left,
        },
        position,
        inset: if sticky { Rect::auto() } else { Rect { left: inset(&p.left), right: inset(&p.right), top: inset(&p.top), bottom: inset(&p.bottom) } },
        size: taffy::geometry::Size { width: size(&p.width), height: size(&p.height) },
        min_size: taffy::geometry::Size { width: least(&p.min_width), height: least(&p.min_height) },
        max_size: taffy::geometry::Size { width: most(&p.max_width), height: most(&p.max_height) },
        aspect_ratio: match &p.aspect_ratio.ratio {
            style::values::generics::position::PreferredRatio::Ratio(r) if r.0.0 > 0.0 && r.1.0 > 0.0 => Some(r.0.0 / r.1.0),
            _ => None,
        },
        margin: Rect { left: margin(&m.margin_left), right: margin(&m.margin_right), top: margin(&m.margin_top), bottom: margin(&m.margin_bottom) },
        padding: Rect { left: lp(&pad.padding_left.0), right: lp(&pad.padding_right.0), top: lp(&pad.padding_top.0), bottom: lp(&pad.padding_bottom.0) },
        border: Rect { left, right, top, bottom },
        align_items: items(p.align_items.0).unwrap_or(AlignItems::NORMAL),
        align_self: items(p.align_self.0),
        justify_items: items(p.justify_items.computed.0.0).unwrap_or(AlignItems::NORMAL),
        justify_self: items(p.justify_self.0),
        align_content: content(p.align_content.primary()),
        justify_content: content(p.justify_content.primary()),
        gap: taffy::geometry::Size { width: gap(&p.column_gap), height: gap(&p.row_gap) },
        text_align: match s.get_inherited_text().text_align {
            T::MozCenter => TextAlign::LegacyCenter,
            T::MozLeft => TextAlign::LegacyLeft,
            T::MozRight => TextAlign::LegacyRight,
            _ => TextAlign::Auto,
        },
        flex_direction: match p.flex_direction {
            style::computed_values::flex_direction::T::Row => FlexDirection::Row,
            style::computed_values::flex_direction::T::RowReverse => FlexDirection::RowReverse,
            style::computed_values::flex_direction::T::Column => FlexDirection::Column,
            style::computed_values::flex_direction::T::ColumnReverse => FlexDirection::ColumnReverse,
        },
        flex_wrap: match p.flex_wrap {
            style::values::computed::FlexWrap::WRAP => FlexWrap::Wrap,
            style::values::computed::FlexWrap::WRAP_REVERSE => FlexWrap::WrapReverse,
            _ => FlexWrap::NoWrap,
        },
        flex_basis: match &p.flex_basis {
            style::values::generics::flex::GenericFlexBasis::Content => Dimension::content(),
            style::values::generics::flex::GenericFlexBasis::Size(v) => size(v),
        },
        flex_grow: p.flex_grow.0,
        flex_shrink: p.flex_shrink.0,
        grid_template_columns: columns,
        grid_template_column_names: column_names,
        grid_template_rows: rows,
        grid_template_row_names: row_names,
        grid_auto_columns: p.grid_auto_columns.0.iter().map(track).collect(),
        grid_auto_rows: p.grid_auto_rows.0.iter().map(track).collect(),
        grid_auto_flow: {
            use style::values::specified::position::GridAutoFlow as G;
            match (p.grid_auto_flow.contains(G::ROW), p.grid_auto_flow.contains(G::DENSE)) {
                (true, false) => GridAutoFlow::Row,
                (true, true) => GridAutoFlow::RowDense,
                (false, false) => GridAutoFlow::Column,
                (false, true) => GridAutoFlow::ColumnDense,
            }
        },
        grid_template_areas: match &p.grid_template_areas {
            GridTemplateAreas::None => None,
            GridTemplateAreas::Areas(a) => Some(taffy::style::GridTemplateAreas {
                areas: a.0.areas.iter().map(|a| taffy::style::GridTemplateArea {
                    name: a.name.to_string(),
                    row_start: a.rows.start as u16,
                    row_end: a.rows.end as u16,
                    column_start: a.columns.start as u16,
                    column_end: a.columns.end as u16,
                }).collect(),
                row_count: a.0.strings.len() as u16,
                column_count: a.0.width as u16,
            }),
        },
        grid_row: Line { start: place(&p.grid_row_start), end: place(&p.grid_row_end) },
        grid_column: Line { start: place(&p.grid_column_start), end: place(&p.grid_column_end) },
        ..Style::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_css_says_is_what_the_layout_gets() {
        let s = crate::looks::tests::look_of("display:grid;position:absolute;left:10%;width:calc(50% - 4px);height:max-content;margin:auto 3px;padding-top:2px;border:4px none;border-left-style:solid;gap:5px 6px;justify-content:space-between;align-items:center;order:2;grid-template-columns:[a] 100px repeat(2, minmax(10px, 1fr));grid-column:2 / span 3;box-sizing:border-box;overflow:hidden auto");
        let t = of(&s);
        assert_eq!((t.display, t.position, t.inset.left), (Display::Grid, Position::Absolute, LengthPercentageAuto::percent(under(0.1))));
        assert_eq!((t.size.height, t.margin.top, t.margin.left), (Dimension::max_content(), LengthPercentageAuto::auto(), LengthPercentageAuto::length(3.0)));
        // A border that isn't drawn takes no room.
        assert_eq!((t.border.left, t.border.top, t.padding.top), (length(4.0), length(0.0), length(2.0)));
        assert_eq!((t.gap.height, t.gap.width, t.justify_content, t.align_items), (length(5.0), length(6.0), JustifyContent::SPACE_BETWEEN, AlignItems::CENTER));
        assert_eq!((t.grid_template_columns.len(), t.grid_template_column_names[0].clone()), (2, vec!["a".to_string()]));
        assert_eq!((t.grid_column.start, t.grid_column.end, t.box_sizing), (line(2), GridPlacement::Span(3), BoxSizing::BorderBox));
        // SAFETY: the look is still here.
        assert_eq!(unsafe { calc(t.size.width.calc_value(), 200.0) }, 96.0);
    }
}
