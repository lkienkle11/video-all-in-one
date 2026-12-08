## CHOOSEN SKILLS FOR THIS TASK
- using-superpowers --- Step 0, workflow order and gates
- select-skills-usp --- record skills and get confirmation before each step
- diff-type-subagents --- ask who does each producing step (delegate / self / compare); orchestrator checks and reviews
- brainstorming --- Step 1, triage of the customer bug report for v0.4.0, scope, goals/non-goals, spec
- systematic-debugging --- B1, root cause and exact location of every reported bug before any fix
- business-analyst --- turn the raw bug report into requirements and acceptance criteria
- web-research --- B2, platform facts per bug; also read the 3 design skill repos (impeccable, website-redesign-skill, taste-skill) before installing
- gpui-kit --- UI components, state, layout, overlays in the GPUI app
- gpui-kit-design-guides --- normative design rules for every screen and layout change
- gpui-video-timeline --- preview, timeline, playhead, seek bugs
- media-pipeline-engineering --- FFmpeg / yt-dlp, cut, merge, export bugs
- durable-local-jobs --- job queue, batch results, retry and cancel bugs
- sqlite --- persistence bugs, if the report touches stored data
- rust --- fixes in the Rust crates
- rust-async-patterns --- async/background task bugs
- security-and-hardening --- path/URL validation, signing, updater safety
- observability-and-instrumentation --- logs/diagnostics so future customer bugs are traceable
- structure-codebase --- where new UI/mockup/fix code belongs
- impeccable (to be downloaded, needs your permission) --- layout creativity and UI craft, install into the project
- website-redesign-skill (to be downloaded, needs your permission) --- redesign approach for layouts
- taste-skill (to be downloaded, needs your permission) --- visual taste and polish
- ffmpeg --- probe media when reproducing bugs
- writing-plans --- Step 2, plan, only AFTER the mockups are approved
- using-git-worktrees --- Step 3, isolated branch
- subagent-driven-development --- Step 4, execution option
- executing-plans --- Step 4, execution option
- test-driven-development --- Step 4, failing test first for every fix
- verification-before-completion --- Step 5
- requesting-code-review --- Step 6
- receiving-code-review --- Step 6, handling findings
- finishing-a-development-branch --- Step 7

## STEP 1:
- brainstorming
- systematic-debugging
- business-analyst
- web-research
- diff-type-subagents

## STEP 1b: MOCKUPS (HTML UI with fake logic + console UI without logic), before the spec is final and before the plan:
- impeccable
- design-taste-frontend
- gpui-kit-design-guides
- gpui-kit
- web-research
- diff-type-subagents

## STEP 1a: DESIGN SKILL (one self-contained GPUI UI/UX design skill distilled from impeccable, design-taste-frontend, website-redesign-skill and gpui-kit-design-guides; runs BEFORE the mockups):
- web-research
- writing-skills
- impeccable
- design-taste-frontend
- gpui-kit-design-guides
- gpui-kit
- diff-type-subagents

## STEP 1b (confirmed by the user 2026-12-07, "duyệt + ok skill"): mockups MC and MU
- vaio-ui-design
- impeccable
- design-taste-frontend
- frontend-design
- ui-ux-pro-max
- gpui-kit-design-guides
- gpui-kit
- diff-type-subagents

## STEP 1c: WRITTEN DESIGN (spec) for the v0.4.0 bug fixes and redesign, after the mockups were accepted:
- brainstorming
- vaio-ui-design
- gpui-kit-design-guides
- gpui-kit
- gpui-video-timeline
- systematic-debugging
- diff-type-subagents

## STEP 2: IMPLEMENTATION PLAN (spec approved by the owner 2026-12-07, "ok duyệt"):
- writing-plans
- test-driven-development
- gpui-kit
- gpui-kit-design-guides
- vaio-ui-design
- rust
- structure-codebase
- diff-type-subagents

## STEP 3-4: WORKSPACE AND EXECUTION (plan approved, owner chose subagent-driven, "subagent đi"):
- using-git-worktrees
- subagent-driven-development
- diff-type-subagents
- test-driven-development
- verification-before-completion
- systematic-debugging
- rust
- gpui-kit
- gpui-kit-design-guides
- vaio-ui-design
- gpui-video-timeline

## CHOOSEN SKILLS FOR THIS TASK (added 2026-12-08 on the owner's request)
- global-memory --- recall recorded decisions and owner corrections before acting
- vaio-ui-design --- design rules of this app's screens and controls
- frontend-design --- visual direction and typography
- ui-ux-pro-max --- UX guidelines, accessibility, interaction states
- design-taste-frontend --- visual taste and polish
- refactoring --- behaviour-preserving cleanup after tests pass

## STEP 3-4 (revised and confirmed by the owner 2026-12-08, replaces the earlier STEP 3-4 list):
- global-memory
- using-git-worktrees
- subagent-driven-development
- diff-type-subagents
- test-driven-development
- verification-before-completion
- systematic-debugging
- rust
- rust-async-patterns
- structure-codebase
- refactoring
- gpui-kit
- gpui-kit-design-guides
- gpui-video-timeline
- vaio-ui-design
- frontend-design
- ui-ux-pro-max
- impeccable
- design-taste-frontend
- media-pipeline-engineering
- ffmpeg
- durable-local-jobs
- observability-and-instrumentation
- web-research
