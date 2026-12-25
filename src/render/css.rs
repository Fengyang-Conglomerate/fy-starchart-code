//! GitHub README-compatible pure-CSS `@keyframes` stylesheets with `prefers-reduced-motion` static fallback.

/// Returns the inline `<style>` block for single-repository charts (empty string when `no_animate = true`).
#[must_use]
pub fn repo_animation_style(no_animate: bool) -> &'static str {
    if no_animate {
        return "";
    }
    r"<style>
@keyframes fyDraw{from{stroke-dashoffset:var(--dash-len,1100)}to{stroke-dashoffset:0}}
@keyframes fyFade{from{opacity:0}to{opacity:1}}
@keyframes fyPop{0%{opacity:0;transform:scale(.75) translateY(4px)}70%{opacity:1;transform:scale(1.04) translateY(-1px)}100%{opacity:1;transform:scale(1) translateY(0)}}
@keyframes fyPulse{0%,100%{opacity:.55;transform:scale(1)}50%{opacity:.12;transform:scale(1.9)}}
.fy-draw{stroke-dasharray:var(--dash-len,1100);stroke-dashoffset:var(--dash-len,1100);animation:fyDraw 1.5s cubic-bezier(.22,1,.36,1) var(--delay,0s) forwards}
.fy-fade{opacity:0;animation:fyFade .8s ease-out var(--delay,.25s) forwards}
.fy-pop{opacity:0;transform-box:fill-box;transform-origin:center;animation:fyPop .45s cubic-bezier(.34,1.56,.64,1) var(--delay,.6s) forwards}
.fy-pulse{transform-box:fill-box;transform-origin:center;animation:fyPulse 2.6s ease-in-out var(--delay,1.4s) infinite}
@media (prefers-reduced-motion:reduce){.fy-draw,.fy-fade,.fy-pop,.fy-pulse{animation:none!important;opacity:1!important;stroke-dashoffset:0!important;transform:none!important}}
</style>"
}

/// Returns the inline `<style>` block for organization dual-panel boards (including staged heatmap fade-in and bar expansion).
#[must_use]
pub fn org_animation_style(no_animate: bool) -> &'static str {
    if no_animate {
        return "";
    }
    r"<style>
@keyframes fyDraw{from{stroke-dashoffset:var(--dash-len,750)}to{stroke-dashoffset:0}}
@keyframes fyFade{from{opacity:0}to{opacity:1}}
@keyframes fyPop{0%{opacity:0;transform:scale(.75) translateY(4px)}70%{opacity:1;transform:scale(1.04) translateY(-1px)}100%{opacity:1;transform:scale(1) translateY(0)}}
@keyframes fyPulse{0%,100%{opacity:.55;transform:scale(1)}50%{opacity:.12;transform:scale(1.9)}}
@keyframes fyBar{from{transform:scaleX(0)}to{transform:scaleX(1)}}
.fy-draw{stroke-dasharray:var(--dash-len,750);stroke-dashoffset:var(--dash-len,750);animation:fyDraw 1.4s cubic-bezier(.22,1,.36,1) var(--delay,0s) forwards}
.fy-fade{opacity:0;animation:fyFade .8s ease-out var(--delay,.25s) forwards}
.fy-pop{opacity:0;transform-box:fill-box;transform-origin:center;animation:fyPop .45s cubic-bezier(.34,1.56,.64,1) var(--delay,.5s) forwards}
.fy-pulse{transform-box:fill-box;transform-origin:center;animation:fyPulse 2.6s ease-in-out var(--delay,1.3s) infinite}
.fy-bar{transform-box:fill-box;transform-origin:left center;transform:scaleX(0);animation:fyBar .9s cubic-bezier(.22,1,.36,1) var(--delay,.85s) forwards}
.fy-map{opacity:0;animation:fyFade .65s ease-out var(--delay,.35s) forwards}
@media (prefers-reduced-motion:reduce){.fy-draw,.fy-fade,.fy-pop,.fy-pulse,.fy-bar,.fy-map{animation:none!important;opacity:1!important;stroke-dashoffset:0!important;transform:none!important}}
</style>"
}
