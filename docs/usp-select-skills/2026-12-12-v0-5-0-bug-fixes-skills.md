## CHOOSEN SKILLS FOR THIS TASK
- using-superpowers --- Step 0, workflow order and gates
- select-skills-usp --- record skills and get confirmation before each step
- diff-type-subagents --- ask who does each producing step (delegate / self / compare); orchestrator checks and reviews
- brainstorming --- Step 1, triage of the 6 reported v0.5.0 bugs, scope, goals/non-goals, spec
- systematic-debugging --- root cause of each bug before any fix (Bug 1 Bluetooth/wired audio, Bug 2 export failing on all 3 formats, Bug 4 "cannot export 5 videos")
- business-analyst --- turn the raw report into requirements and acceptance criteria (Bug 3 useless video details, Bug 5 format dropdown, Bug 6 version history and copy-support-info)
- web-research --- platform facts: macOS CoreAudio output device change on Bluetooth/wired, sample rate handling
- gpui-kit --- UI components, state, overlays in the GPUI app
- gpui-kit-design-guides --- normative design rules for the details panel, export dialog, version history screen
- vaio-ui-design --- Video All-in-One UI copy, dialogs, "Process all" wording, plain-looking screens
- gpui-video-timeline --- preview playback / audio sync bugs
- media-pipeline-engineering --- FFmpeg / yt-dlp export and format bugs
- durable-local-jobs --- batch/queue behaviour behind "Process all" and the 5-video error
- sqlite --- only if version history or stored data is touched
- rust --- fixes in the Rust crates
- rust-async-patterns --- audio output / background task bugs
- observability-and-instrumentation --- better "copy support info" content and diagnostics
- ffmpeg --- probe media when reproducing the export failures
- run --- launch the real app to reproduce with real interaction (Bug 2 asks for real user-style testing)
- anthropic-skills:computer-use --- drive the real macOS app with mouse and keyboard like a user (needs your permission)
- writing-plans --- Step 2, plan, only after the spec is approved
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

## STEP 2:
- writing-plans
- diff-type-subagents
- test-driven-development
- media-pipeline-engineering
- durable-local-jobs
- gpui-kit
- vaio-ui-design

## STEP 3:
- using-git-worktrees

## STEP 4:
- subagent-driven-development
- test-driven-development
- diff-type-subagents
- systematic-debugging
- rust
- media-pipeline-engineering
- durable-local-jobs
- gpui-kit
- vaio-ui-design
- verification-before-completion
- using-superpowers
- select-skills-usp
- gpui-video-timeline
- gpui-kit-design-guides
- rust-async-patterns
- ffmpeg
- sqlite
- observability-and-instrumentation
- requesting-code-review
- receiving-code-review
- run
- anthropic-skills:computer-use
- finishing-a-development-branch
