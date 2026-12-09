# Shellglow design principles

The review standard for every UI and motion change. These are **judgement rules for telling good from bad**, not implementation recipes; implementation follows Slint's capabilities and ADRs 0001–0003.

## 1. Purpose and restraint

- Every element earns its place. Show the common path first; advanced options one level deeper.
- **Frequency decides motion.** Actions repeated hundreds of times a day (typing, tab switching, command palette, splitting panes, shortcuts) are instant and still. Occasional surfaces (sheets, host editor, toasts, transfer progress) may animate. Rare moments (first run, empty states) may carry a little delight.
- Motion must name its purpose: feedback, spatial consistency, state change, or bridging a jarring change. "It looks nice" is no purpose.
- Data the user is reading or acting on — terminal output, file lists, logs — stays still.

## 2. Response

- Feedback starts on press, not on release.
- Feedback is continuous during an interaction (drag, resize, slider), never only at the end.
- Every artificial wait on the input path is a defect.

## 3. Direct manipulation and interruptibility

- Dragged things stay glued to the pointer and respect the grab offset.
- Any animation can be grabbed or redirected mid-flight; it continues from where it is on screen, never jumps to its old target.
- Input is never locked during a transition.
- Gesture-driven motion carries the release velocity forward; small flicks project to where they're going.
- At edges, resist progressively (rubber-band) instead of stopping dead.

## 4. Spatial consistency

- Things leave the way they came. A sheet from the right dismisses to the right.
- Popovers and menus grow from the control that opened them. Modals are centred.

## 5. Timing

| Surface | Budget |
|---|---|
| Press feedback | 100–160 ms |
| Tooltips, small popovers | 125–200 ms |
| Menus, dropdowns | 150–250 ms |
| Sheets, dialogs | 200–500 ms |

- Entering motion decelerates (ease-out); nothing in the UI starts slow and speeds up.
- Default settle has no overshoot. Bounce is reserved for motion the user threw.
- Nothing scales from zero; entrances start near full size (≈ 0.95–0.97) with opacity.

## 6. Performance is part of design

- Animate position and opacity; avoid animating layout.
- Smooth on a mid-range machine at 120 Hz is the bar, not smooth on the developer's machine.
- Startup and typing never wait on animation.

## 7. Materials, depth, hierarchy

- Translucency and depth express hierarchy, not decoration. Never stack translucent on translucent.
- Hierarchy comes from order, spacing, contrast and weight together — not size alone.
- Separate floating chrome from content with a soft edge, not a hard divider, and only where they overlap.

## 8. Typography

- Large text tightens tracking and leading; body text stays near neutral.
- Respect the OS text-scale setting; layouts scale with text.
- Terminal typography is the user's choice; never override it for style.

## 9. Familiarity and wayfinding

- Same look → same behaviour → same place, everywhere.
- Every screen answers: where am I, what can I do, how do I get out.
- Labels are specific ("Hosts", "Transfers", "AI Access"), never vague ("Home", "Misc").

## 10. Agency and forgiveness

- Prefer undo over confirmation. Confirm only destructive, irreversible actions — sparingly, so confirmations stay meaningful.
- AI-driven actions are always visible, labelled, and stoppable (kill switch).

## 11. Feedback kinds

Four kinds, each with a consistent treatment: **status**, **completion**, **warning**, **error**. Validate inline, not on submit.

## 12. Accessibility

- Reduced motion → cross-fades or instant changes; no slides or overshoot.
- Reduced transparency → solid surfaces.
- Increased contrast → solid backgrounds with defined borders.
- Every non-terminal control is keyboard-reachable and screen-reader-named.
- Company accent colours must pass contrast in every theme (ADR 0005 B3).

## Review checklist

A change passes when, for every element it touches:

- [ ] Its frequency tier justifies any motion it has.
- [ ] Motion has a named purpose and sits within the timing budget.
- [ ] It responds on press and is interruptible.
- [ ] Enter/exit paths are symmetric; origin is the trigger.
- [ ] Values come from the `Theme` global; strings use `@tr()`.
- [ ] Reduced motion, reduced transparency and high contrast all render correctly.
- [ ] Keyboard and screen reader can reach and operate it.
