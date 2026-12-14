use iced::{widget::svg, Color};

#[derive(Clone, Copy)]
pub enum Icon {
    Search,
    All,
    Plus,
    Close,
    Info,
    Settings,
    Focus,
    Sun,
    Moon,
    System,
    ShowSessions,
    HideSessions,
    Worker,
    Cube,
    Branch,
    Worktree,
    Supervisor,
    Approval,
    Review,
    Download,
    ChevronRight,
    ChevronDown,
    Keyboard,
    KeyboardOff,
    PaneHide,
    PaneClose,
    #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
    PaneReload,
    PaneOpen,
    ShareFolder,
    SharePort,
    ShareChevron,
    ShareCopy,
    ShareClose,
}
impl Icon {
    fn body(self) -> &'static str {
        match self{
 Self::Search=>"<circle cx='7' cy='7' r='4.5'/><path d='m10.5 10.5 3.5 3.5'/>",
 Self::All=>"<rect x='2.5' y='2.5' width='4.5' height='4.5' rx='1'/><rect x='9' y='2.5' width='4.5' height='4.5' rx='1'/><rect x='2.5' y='9' width='4.5' height='4.5' rx='1'/><rect x='9' y='9' width='4.5' height='4.5' rx='1'/>",
 Self::Plus=>"<path d='M8 3.5v9M3.5 8h9'/>",Self::Close=>"<path d='m4.5 4.5 7 7m0-7-7 7'/>",
 Self::Download=>"<path d='M8 2.4v6.6M5.1 6.3 8 9.2l2.9-2.9M3 12.4h10'/>",
 Self::Info=>"<circle cx='8' cy='8' r='6'/><path d='M8 7.2v3.6M8 5.2v.01'/>",
 Self::Settings=>r#"<path d='M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z' />
            <circle cx='12' cy='12' r='3' />"#,
 Self::Focus=>"<path d='M6 2H2v4M10 2h4v4M14 10v4h-4M6 14H2v-4'/>",
 Self::Sun=>"<path d='M8 4.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7ZM8 0v2M8 14v2M0 8h2M14 8h2M2.3 2.3l1.4 1.4M12.3 12.3l1.4 1.4M13.7 2.3l-1.4 1.4M3.7 12.3l-1.4 1.4'/>",
 Self::Moon=>"<path fill='currentColor' d='M13 10.2A5.6 5.6 0 0 1 5.8 3a5.7 5.7 0 1 0 7.2 7.2Z'/>",Self::System=>"<path fill='currentColor' d='M8 1.5a6.5 6.5 0 1 0 0 13Z'/>",
 Self::ShowSessions=>"<path d='M3.5 3.5 8 8l-4.5 4.5M8.5 3.5 13 8l-4.5 4.5'/>",
 Self::HideSessions=>"<path d='M12.5 3.5 8 8l4.5 4.5M7.5 3.5 3 8l4.5 4.5'/>",

 Self::Worker=>"<circle cx='8' cy='5' r='2.4'/><path d='M3.8 13c.5-2.4 2-3.6 4.2-3.6s3.7 1.2 4.2 3.6'/>",
 Self::Cube=>"<path d='M8 2.2 13.2 5.1v5.8L8 13.8 2.8 10.9V5.1zM8 8.1 13.2 5.1M8 8.1 2.8 5.1M8 8.1v5.7'/>",
 Self::Worktree=>"<path d='M2 4h3l5 8h4M10 4h4'/>",
 Self::Branch=>"<circle cx='4' cy='3' r='1.5'/><circle cx='12' cy='3' r='1.5'/><circle cx='4' cy='13' r='1.5'/><path d='M4 4.5v7M12 4.5C12 8 4 5 4 9'/>",
 Self::Supervisor=>"<path d='M8 3v3m-4 6V9h8v3M4 12v1m8-1v1'/><circle cx='8' cy='2.5' r='1.4'/><circle cx='4' cy='13' r='1.4'/><circle cx='12' cy='13' r='1.4'/>",
 Self::Review=>"<path d='M2.5 2.5h11v8h-6l-3 3v-3h-2zM5.5 5.5h5M5.5 7.5h3'/>",
 Self::Approval=>"<path d='M8 1.5 2.5 3.5v4c0 3.3 2.3 5.9 5.5 7 3.2-1.1 5.5-3.7 5.5-7v-4z'/><path d='m5.5 8 1.8 1.8L10.8 6.3'/>",
 Self::ChevronRight=>"<path d='M5.5 3.5 10 8l-4.5 4.5'/>",
 Self::ChevronDown=>"<path d='M12.5 5.5 8 10 3.5 5.5'/>",
 Self::Keyboard=>"<rect x='1.5' y='4' width='13' height='8' rx='1.5'/><path d='M4 6.5h.01M6.3 6.5h.01M8.6 6.5h.01M10.9 6.5h.01M5 9.5h6'/>",
 Self::KeyboardOff=>"<rect x='1.5' y='4' width='13' height='8' rx='1.5'/><path d='M4 6.5h.01M6.3 6.5h.01M8.6 6.5h.01M10.9 6.5h.01M5 9.5h6'/><path d='M2 2l12 12'/>",
 Self::PaneHide=>"<path d='M1.5 8s2.4-4.5 6.5-4.5S14.5 8 14.5 8s-2.4 4.5-6.5 4.5S1.5 8 1.5 8z'/><circle cx='8' cy='8' r='1.8'/><path d='M2.5 13.5l11-11'/>",
 Self::PaneClose=>"<path d='M4 4l8 8M12 4l-8 8'/>",
 #[cfg(any(target_arch = "wasm32", target_os = "macos", target_os = "linux"))]
 Self::PaneReload=>"<path d='M13 8a5 5 0 1 1-1.5-3.6'/><path d='M13 2.5v3h-3'/>",
 Self::ShareFolder=>"<path d='M2 4.5h4l1.5 1.5H14v6.5H2z'/>",
 Self::SharePort=>"<path d='M6 3.5h6.5V10M12.5 3.5L4 12'/>",
 Self::ShareChevron=>"<path d='M4.5 6.5L8 10l3.5-3.5'/>",
 Self::ShareCopy=>"<path d='M5.5 5.5h7v7h-7zM3.5 10.5v-7h7'/>",
 Self::ShareClose=>"<path d='M4.5 4.5l7 7M11.5 4.5l-7 7'/>",
 Self::PaneOpen=>"<path d='M9 2.5h4.5V7M13.5 2.5 7.5 8.5'/><path d='M12 9.5v3.5a1 1 0 0 1-1 1H3a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1h3.5'/>",}
    }

    fn stroke_width(self) -> f32 {
        const REVIEW_STROKE: f32 = 1.3;
        /// `.sb-session-role svg` in the dashboard draws role glyphs heavier.
        const ROLE_STROKE: f32 = 1.7;
        const DEFAULT_STROKE: f32 = 1.4;
        match self {
            Self::Review => REVIEW_STROKE,
            Self::Worker | Self::Supervisor => ROLE_STROKE,
            _ => DEFAULT_STROKE,
        }
    }

    pub fn svg<'a>(self, size: f32, color: Color) -> svg::Svg<'a> {
        let body = self.body();
        let viewbox = if matches!(self, Self::Settings) {
            24
        } else {
            16
        };
        let stroke_width = self.stroke_width();
        let value=format!("<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {viewbox} {viewbox}' fill='none' color='rgb({0},{1},{2})' stroke='rgb({0},{1},{2})' stroke-width='{stroke_width}' stroke-linecap='round' stroke-linejoin='round'>{body}</svg>",(color.r*255.0)as u8,(color.g*255.0)as u8,(color.b*255.0)as u8);
        svg(svg::Handle::from_memory(value.into_bytes()))
            .width(size)
            .height(size)
    }

    /// The icon as a monochrome SVG for tinting, with the given stroke width.
    pub fn handle(self, stroke: f32) -> svg::Handle {
        let viewbox = if matches!(self, Self::Settings) {
            24
        } else {
            16
        };
        let value = format!(
            "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 {viewbox} {viewbox}' fill='none' color='black' stroke='black' stroke-width='{stroke}' stroke-linecap='round' stroke-linejoin='round'>{}</svg>",
            self.body()
        );
        svg::Handle::from_memory(value.into_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_glyphs_match_the_dashboard_role_badge() {
        assert_eq!(
            Icon::Supervisor.body(),
            "<path d='M8 3v3m-4 6V9h8v3M4 12v1m8-1v1'/><circle cx='8' cy='2.5' r='1.4'/><circle cx='4' cy='13' r='1.4'/><circle cx='12' cy='13' r='1.4'/>"
        );
        assert_eq!(
            Icon::Worker.body(),
            "<circle cx='8' cy='5' r='2.4'/><path d='M3.8 13c.5-2.4 2-3.6 4.2-3.6s3.7 1.2 4.2 3.6'/>"
        );
        assert_eq!(Icon::Supervisor.stroke_width(), 1.7);
        assert_eq!(Icon::Worker.stroke_width(), 1.7);
        assert_eq!(Icon::Search.stroke_width(), 1.4);
    }
}
