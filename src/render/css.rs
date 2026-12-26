//! GitHub README-compatible pure-CSS `@keyframes` stylesheets with `prefers-reduced-motion` static fallback.

/// Returns the inline `<style>` block for single-repository charts (empty string when `no_animate = true`).
///
/// Animations control initial/final states via `@keyframes` with `both` fill mode instead of static
/// `opacity:0` or `stroke-dashoffset` on base classes, so non-animated SVG renderers display the
/// complete final chart.
#[must_use]
pub fn repo_animation_style(no_animate: bool) -> &'static str {
    if no_animate {
        return "";
    }
    r"<style>
@keyframes fyDraw{from{stroke-dasharray:var(--dash-len,1100);stroke-dashoffset:var(--dash-len,1100)}to{stroke-dasharray:var(--dash-len,1100);stroke-dashoffset:0}}
@keyframes fyFade{from{opacity:0}to{opacity:1}}
@keyframes fyPop{0%{opacity:0;transform:scale(.75) translateY(4px)}70%{opacity:1;transform:scale(1.04) translateY(-1px)}100%{opacity:1;transform:scale(1) translateY(0)}}
@keyframes fyPulse{0%,100%{opacity:.55;transform:scale(1)}50%{opacity:.12;transform:scale(1.9)}}
.fy-draw{animation:fyDraw 1.5s cubic-bezier(.22,1,.36,1) var(--delay,0s) both}
.fy-fade{animation:fyFade .8s ease-out var(--delay,.25s) both}
.fy-pop{transform-box:fill-box;transform-origin:center;animation:fyPop .45s cubic-bezier(.34,1.56,.64,1) var(--delay,.6s) both}
.fy-pulse{transform-box:fill-box;transform-origin:center;animation:fyPulse 2.6s ease-in-out var(--delay,1.4s) infinite}
@media (prefers-reduced-motion:reduce){.fy-draw,.fy-fade,.fy-pop,.fy-pulse{animation:none!important;opacity:1!important;stroke-dasharray:none!important;stroke-dashoffset:0!important;transform:none!important}}
</style>"
}

/// Returns the inline `<style>` block for organization dual-panel boards (including staged heatmap fade-in and bar expansion while keeping full static visibility).
#[must_use]
pub fn org_animation_style(no_animate: bool) -> &'static str {
    if no_animate {
        return "";
    }
    r"<style>
@keyframes fyDraw{from{stroke-dasharray:var(--dash-len,750);stroke-dashoffset:var(--dash-len,750)}to{stroke-dasharray:var(--dash-len,750);stroke-dashoffset:0}}
@keyframes fyFade{from{opacity:0}to{opacity:1}}
@keyframes fyPop{0%{opacity:0;transform:scale(.75) translateY(4px)}70%{opacity:1;transform:scale(1.04) translateY(-1px)}100%{opacity:1;transform:scale(1) translateY(0)}}
@keyframes fyPulse{0%,100%{opacity:.55;transform:scale(1)}50%{opacity:.12;transform:scale(1.9)}}
@keyframes fyBar{from{transform:scaleX(0)}to{transform:scaleX(1)}}
.fy-draw{animation:fyDraw 1.4s cubic-bezier(.22,1,.36,1) var(--delay,0s) both}
.fy-fade{animation:fyFade .8s ease-out var(--delay,.25s) both}
.fy-pop{transform-box:fill-box;transform-origin:center;animation:fyPop .45s cubic-bezier(.34,1.56,.64,1) var(--delay,.5s) both}
.fy-pulse{transform-box:fill-box;transform-origin:center;animation:fyPulse 2.6s ease-in-out var(--delay,1.3s) infinite}
.fy-bar{transform-box:fill-box;transform-origin:left center;animation:fyBar .9s cubic-bezier(.22,1,.36,1) var(--delay,.85s) both}
.fy-map{animation:fyFade .65s ease-out var(--delay,.35s) both}
@media (prefers-reduced-motion:reduce){.fy-draw,.fy-fade,.fy-pop,.fy-pulse,.fy-bar,.fy-map{animation:none!important;opacity:1!important;stroke-dasharray:none!important;stroke-dashoffset:0!important;transform:none!important}}
</style>"
}
