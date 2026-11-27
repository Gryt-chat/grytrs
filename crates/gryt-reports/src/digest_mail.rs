//! `digestMail.ts`: the weekly digest, written out by hand the way the TS template is.

pub struct Week {
    pub from: String,
    pub to: String,
    pub bug: i64,
    pub feedback: i64,
    pub open_now: i64,
    pub total_bug: i64,
    pub total_feedback: i64,
    pub by_app: Vec<(String, i64)>,
    pub waitlist_total: i64,
    pub waitlist_this_week: i64,
    pub waitlist_news: i64,
    /// Plan id and count, in the order the database gave them.
    pub by_plan: Vec<(String, i64)>,
}

pub struct Mail {
    pub subject: String,
    pub text: String,
    pub html: String,
}

const PAPER: &str = "#f1f2f7";
const SURFACE: &str = "#ffffff";
const SURFACE_RAISED: &str = "#f7f8fb";
const BORDER: &str = "#dadde6";
const TEXT: &str = "#1f2129";
const MUTED: &str = "#5b5d65";
const ACCENT: &str = "#968ff8";
const ON_ACCENT: &str = "#0c0a20";
const SECONDARY: &str = "#7dd3fc";
const SUCCESS: &str = "#4ade80";
const WARNING: &str = "#fbbf24";
const SERIES: [&str; 4] = [ACCENT, SECONDARY, SUCCESS, WARNING];
const R_LG: &str = "20px";
const R_FULL: &str = "999px";

pub const FONT: &str = "'Atkinson Hyperlegible', -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, Helvetica, Arial, sans-serif";

/// The content id the mark is attached under.
pub const MARK_CID: &str = "gryt-mark";

pub fn app_name(app: &str) -> String {
    match app {
        "desktop" => "Desktop app".into(),
        "web" => "Web app".into(),
        "mobile" => "Mobile app".into(),
        "cli" => "CLI".into(),
        "unknown" => "Unidentified".into(),
        _ => {
            let u: Vec<u16> = app.encode_utf16().collect();
            match u.first() {
                Some(&c) if char::from_u32(u32::from(c)).is_some() => {
                    let head: String = char::from_u32(u32::from(c)).map(|c| c.to_uppercase().collect()).unwrap_or_default();
                    format!("{head}{}", String::from_utf16_lossy(&u[1..]))
                }
                _ => app.to_string(),
            }
        }
    }
}

const PLANS: [(&str, &str); 4] = [("friends", "Friends"), ("community", "Community"), ("large", "Large"), ("none", "No plan picked")];

fn plans_of(by_plan: &[(String, i64)]) -> Vec<(&'static str, i64)> {
    PLANS.iter().filter_map(|(id, name)| by_plan.iter().find(|(k, n)| k == id && *n != 0).map(|(_, n)| (*name, *n))).collect()
}

pub fn esc(value: &str) -> String {
    value.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The news, as a sentence rather than a dashboard.
pub fn headline(bug: i64, feedback: i64) -> String {
    if bug == 0 && feedback == 0 {
        return "Nothing arrived this week.".into();
    }
    if feedback == 0 {
        return format!("{}, and no feedback.", plural(bug, "bug report", "bug reports"));
    }
    if bug == 0 {
        return format!("{} of feedback, and no bugs.", plural(feedback, "piece", "pieces"));
    }
    format!("{} and {} of feedback.", plural(bug, "bug report", "bug reports"), plural(feedback, "piece", "pieces"))
}

/// Local date parts of an ISO instant: day of month, month (0 to 11), year.
pub fn local_parts(iso: &str) -> Option<(i64, usize, i64)> {
    let ms = crate::time::parse_iso(iso)?;
    let l = crate::time::local(ms);
    Some((l.day, l.month, l.year))
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

pub fn range(from_iso: &str, to_iso: &str) -> String {
    let (Some((fd, fm, fy)), Some((td, tm, ty))) = (local_parts(from_iso), local_parts(to_iso)) else { return "NaN".into() };
    if fm == tm && fy == ty {
        format!("{fd} – {td} {} {ty}", MONTHS[tm])
    } else {
        format!("{fd} {} – {td} {} {ty}", MONTHS[fm], MONTHS[tm])
    }
}

fn row(count: i64, label: &str, last: bool) -> String {
    let pad = if last { "14px 0 0 0" } else { "14px 0" };
    format!(
        r#"
      <tr>
        <td width="56" valign="middle" align="left" class="ink" style="width:56px;padding:{pad};font:700 30px/1 {FONT};color:{TEXT};letter-spacing:-0.02em;">{count}</td>
        <td valign="middle" class="ink" style="padding:{pad};font:400 15px/1.35 {FONT};color:{TEXT};">{label}</td>
      </tr>"#,
        label = esc(label)
    )
}

fn waitlist_card(w: &Week) -> String {
    let plans: String = plans_of(&w.by_plan)
        .iter()
        .map(|(name, n)| {
            format!(
                r#"<tr>
        <td class="ink" style="padding:7px 0;font:400 14px/1.4 {FONT};color:{TEXT};">{name}</td>
        <td align="right" class="ink" style="padding:7px 0;font:700 14px/1.4 {FONT};color:{TEXT};">{n}</td>
      </tr>"#,
                name = esc(name)
            )
        })
        .collect();
    let people = row(w.waitlist_total, if w.waitlist_total == 1 { "person on the list" } else { "people on the list" }, false);
    let joined = row(w.waitlist_this_week, "joined this week", false);
    let news = row(w.waitlist_news, "want the newsletter", true);
    let by_plan = if plans.is_empty() {
        String::new()
    } else {
        format!(
            r#"<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:18px;">
      <tr><td colspan="2" class="ink-soft edge" style="border-top:1px solid {BORDER};padding:14px 0 4px 0;font:400 13px/1.5 {FONT};color:{MUTED};">By the plan they asked about</td></tr>
      {plans}
    </table>"#
        )
    };
    format!(
        r#"<tr><td class="surface edge" style="background:{SURFACE};border:1px solid {BORDER};border-radius:{R_LG};padding:24px 28px;">
    <div class="ink" style="font:700 15px/1.4 {FONT};color:{TEXT};">Gryt Cloud waitlist</div>
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:2px;">
      {people}
      {joined}
      {news}
    </table>
    {by_plan}
  </td></tr>

  <tr><td height="12" style="height:12px;font-size:0;line-height:12px;">&nbsp;</td></tr>"#
    )
}

/// Where reports come from, as one bar. Segments under 3% get 3%.
fn bar(by_app: &[(String, i64)], total: i64) -> String {
    if total == 0 || by_app.is_empty() {
        return String::new();
    }
    let cells: String = by_app
        .iter()
        .enumerate()
        .map(|(i, (_, count))| {
            let pct = ((*count as f64 / total as f64 * 100.0).round()).max(3.0);
            let colour = SERIES[i % SERIES.len()];
            let (first, last) = (i == 0, i == by_app.len() - 1);
            let radius = format!("{} {} {} {}", if first { R_FULL } else { "0" }, if last { R_FULL } else { "0" }, if last { R_FULL } else { "0" }, if first { R_FULL } else { "0" });
            format!(r#"<td width="{pct}%" style="width:{pct}%;height:10px;background:{colour};border-radius:{radius};font-size:0;line-height:10px;">&nbsp;</td>"#)
        })
        .collect();
    let legend: String = by_app
        .iter()
        .enumerate()
        .map(|(i, (app, count))| {
            let colour = SERIES[i % SERIES.len()];
            format!(
                r#"<tr>
        <td width="10" valign="middle" style="width:10px;padding:7px 0;">
          <div style="width:10px;height:10px;border-radius:{R_FULL};background:{colour};font-size:0;line-height:10px;">&nbsp;</div>
        </td>
        <td valign="middle" class="ink" style="padding:7px 0 7px 10px;font:400 14px/1.4 {FONT};color:{TEXT};">{name}</td>
        <td valign="middle" align="right" class="ink" style="padding:7px 0;font:700 14px/1.4 {FONT};color:{TEXT};">{count}</td>
      </tr>"#,
                name = esc(&app_name(app))
            )
        })
        .collect();
    format!(
        r#"
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:14px;">
      <tr>{cells}</tr>
    </table>
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:6px;">
      {legend}
    </table>"#
    )
}

const HEAD_STYLE: &str = r#"<style>
  /* Apple Mail and iOS honour this; Gmail strips it, which is why every cell
     below also states its colours inline. */
  @media (prefers-color-scheme: dark) {
    .paper { background:#111318 !important; }
    .surface { background:#1a1d24 !important; }
    .raised { background:#1e2028 !important; }
    .ink { color:#e0e0e6 !important; }
    .ink-soft { color:#888888 !important; }
    .edge { border-color:#2b303d !important; }
  }
  @media (max-width:479px) {
    .pad { padding-left:20px !important; padding-right:20px !important; }
    .date { display:block !important; text-align:left !important; padding:6px 0 0 0 !important; }
  }
</style>"#;

pub fn render(week: &Week, public_url: Option<&str>) -> Mail {
    let total = week.bug + week.feedback;
    let window = range(&week.from, &week.to);
    let inbox = public_url.map(|u| format!("{u}/admin"));
    let lead = headline(week.bug, week.feedback);

    let subject = if total == 0 { format!("Gryt reports — a quiet week ({window})") } else { format!("Gryt reports — {total} this week ({window})") };

    let mut lines: Vec<String> = vec![format!("Gryt reports · {window}"), String::new(), lead.clone(), String::new(), format!("Bugs: {}", week.bug), format!("Feedback: {}", week.feedback)];
    lines.push(format!("Total: {total} this week; {} bugs and {} feedback all told", week.total_bug, week.total_feedback));
    lines.push(String::new());
    if !week.by_app.is_empty() {
        lines.push("Where they come from:".into());
        lines.extend(week.by_app.iter().map(|(a, n)| format!("  {}: {n}", app_name(a))));
        lines.push(String::new());
    }
    lines.push(format!("Gryt Cloud waitlist: {} ({} this week, {} want the newsletter)", week.waitlist_total, week.waitlist_this_week, week.waitlist_news));
    lines.extend(plans_of(&week.by_plan).iter().map(|(name, n)| format!("  {name}: {n}")));
    lines.push(String::new());
    lines.push(if week.open_now == 0 { "Nothing is waiting in the inbox.".into() } else { format!("{} still open in the inbox, counting every week.", week.open_now) });
    lines.push(inbox.as_ref().map(|i| format!("\n{i}")).unwrap_or_default());
    let text = crate::json::utf8(crate::json::trim(&crate::json::u(&lines.join("\n")))).to_string();

    let bug_row = row(week.bug, if week.bug == 1 { "Bug report" } else { "Bug reports" }, false);
    let feedback_row = row(week.feedback, "Feedback", true);
    let (tb, tf) = (week.total_bug, week.total_feedback);
    let s = if tb == 1 { "" } else { "s" };
    let all_total = week.total_bug + week.total_feedback;
    let by_app = if week.by_app.is_empty() {
        String::new()
    } else {
        format!(
            r#"<tr><td class="surface edge" style="background:{SURFACE};border:1px solid {BORDER};border-radius:{R_LG};padding:24px 28px;">
    <div class="ink" style="font:700 15px/1.4 {FONT};color:{TEXT};">Where they come from</div>
    <div class="ink-soft" style="font:400 13px/1.5 {FONT};color:{MUTED};padding-top:2px;">Every report ever taken in, by the app that sent it.</div>
    {bar}
  </td></tr>

  <tr><td height="12" style="height:12px;font-size:0;line-height:12px;">&nbsp;</td></tr>"#,
            bar = bar(&week.by_app, all_total)
        )
    };
    let waitlist = waitlist_card(week);
    let waiting = if week.open_now == 0 { "Nothing is waiting in the inbox.".to_string() } else { format!(r#"<span style="font-weight:700;">{}</span> still open, counting every week."#, week.open_now) };
    let button = match &inbox {
        Some(i) => format!(
            r#"<div style="padding-top:16px;">
      <a href="{}" style="display:inline-block;background:{ACCENT};color:{ON_ACCENT};font:700 14px/20px {FONT};text-decoration:none;padding:8px 20px;border-radius:{R_FULL};">Open the inbox</a>
    </div>"#,
            esc(i)
        ),
        None => String::new(),
    };
    let (title, lead_esc, window_esc) = (esc(&subject), esc(&lead), esc(&window));

    let html = format!(
        r#"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="color-scheme" content="light dark">
<meta name="supported-color-schemes" content="light dark">
<title>{title}</title>
<link href="https://fonts.googleapis.com/css2?family=Atkinson+Hyperlegible:wght@400;700&display=swap" rel="stylesheet">
{HEAD_STYLE}
</head>
<body class="paper" style="margin:0;padding:0;background:{PAPER};">
<span style="display:none;font-size:1px;line-height:1px;max-height:0;max-width:0;opacity:0;overflow:hidden;">{lead_esc}</span>
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" class="paper" style="background:{PAPER};">
<tr><td align="center" style="padding:32px 16px 40px 16px;">
<table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="width:100%;max-width:520px;">

  <!-- Masthead. The mark is the app icon at the size the app uses it. -->
  <tr><td style="padding:0 4px 16px 4px;">
    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0"><tr>
      <td valign="middle" width="32" style="width:32px;">
        <img src="cid:{MARK_CID}" width="32" height="32" alt="Gryt"
             style="display:block;width:32px;height:32px;border:0;border-radius:{R_FULL};">
      </td>
      <td valign="middle" class="ink" style="padding-left:10px;font:700 17px/1.2 {FONT};color:{TEXT};">Gryt</td>
      <td valign="middle" align="right" class="ink-soft date" style="font:400 13px/1.4 {FONT};color:{MUTED};">{window_esc}</td>
    </tr></table>
  </td></tr>

  <!-- Surface: radius 20, 1px border, per @gryt/ui. -->
  <tr><td class="surface edge" style="background:{SURFACE};border:1px solid {BORDER};border-radius:{R_LG};padding:26px 28px;" >
    <div class="ink pad" style="font:700 21px/1.35 {FONT};color:{TEXT};letter-spacing:-0.01em;">{lead_esc}</div>

    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:6px;">
      {bug_row}
      {feedback_row}
    </table>

    <table role="presentation" width="100%" cellpadding="0" cellspacing="0" border="0" style="margin-top:22px;">
      <tr><td class="edge" style="border-top:1px solid {BORDER};padding-top:14px;">
        <span class="ink" style="font:700 15px/1.4 {FONT};color:{TEXT};">{total}</span>
        <span class="ink-soft" style="font:400 15px/1.4 {FONT};color:{MUTED};"> this week &middot; {tb} bug{s} and {tf} feedback all told</span>
      </td></tr>
    </table>
  </td></tr>

  <!-- A td cannot take a margin. Spacer rows are how an email leaves a gap. -->
  <tr><td height="12" style="height:12px;font-size:0;line-height:12px;">&nbsp;</td></tr>

  {by_app}

  {waitlist}

  <!-- What is still waiting. The only part of this you can act on. -->
  <tr><td class="raised edge" style="background:{SURFACE_RAISED};border:1px solid {BORDER};border-radius:{R_LG};padding:22px 28px;">
    <div class="ink" style="font:400 15px/1.45 {FONT};color:{TEXT};">{waiting}</div>
    {button}
  </td></tr>

  <tr><td class="ink-soft" style="padding:20px 8px 0 8px;font:400 12px/1.6 {FONT};color:{MUTED};">
    Once a week, to everyone who can read the report inbox. Reports come from the
    Give feedback and Report a bug forms in the Gryt apps.
  </td></tr>

</table>
</td></tr>
</table>
</body>
</html>"#
    );
    Mail { subject, text, html }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headline_reads_like_the_ts_one() {
        assert_eq!(headline(0, 0), "Nothing arrived this week.");
        assert_eq!(headline(1, 0), "1 bug report, and no feedback.");
        assert_eq!(headline(0, 2), "2 pieces of feedback, and no bugs.");
        assert_eq!(headline(3, 1), "3 bug reports and 1 piece of feedback.");
    }

    #[test]
    fn app_names_are_capitalised_unless_known() {
        assert_eq!((app_name("desktop"), app_name("zeta"), app_name("")), ("Desktop app".into(), "Zeta".to_string(), String::new()));
        assert_eq!(esc("<a href=\"x\">&"), "&lt;a href=&quot;x&quot;&gt;&amp;");
    }
}
