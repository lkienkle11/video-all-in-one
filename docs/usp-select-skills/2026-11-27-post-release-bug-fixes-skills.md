## CHOOSEN SKILLS FOR THIS TASK
- using-superpowers --- Step 0, workflow order and gates
- select-skills-usp --- record skills and get confirmation before each step
- diff-type-subagents --- delegate investigation / review to subagents of other types, orchestrator reviews
- brainstorming --- Step 1, triage of the 15 customer-reported bugs, scope, spec of the fix round
- systematic-debugging --- B1, find root cause and exact location of each bug before proposing any fix
- web-research --- B2, platform facts: macOS Gatekeeper/notarization, Apple Silicon vs Intel, Windows GUI subsystem, native file dialogs, GPUI audio
- business-analyst --- turn the raw bug report into requirements and acceptance criteria (URL feature gap, validation rules)
- gpui-kit --- toast, dialogs, responsive layout, min/max window size, file/folder picker in the GPUI UI
- gpui-kit-design-guides --- toast levels, responsive rules, error placement
- gpui-video-timeline --- video preview and audio playback bug
- media-pipeline-engineering --- file validation, ffprobe checks, yt-dlp URL flow
- durable-local-jobs --- batch result and error reporting from the job queue
- rust --- fixes in the Rust crates (windows subsystem, icons, dialogs)
- security-and-hardening --- file path validation, safe URL input handling, code signing / notarization
- structure-codebase --- where toast, dialog and validation code belong
- writing-plans --- Step 2, ordered fix list after the sprint 1-2 release
- using-git-worktrees --- Step 3, isolated branch
- subagent-driven-development --- Step 4, execution option
- executing-plans --- Step 4, execution option
- test-driven-development --- Step 4, failing test first for every fix
- verification-before-completion --- Step 5
- requesting-code-review --- Step 6
- finishing-a-development-branch --- Step 7

## STEP 1:
- brainstorming
- systematic-debugging
- web-research
- business-analyst
- diff-type-subagents

## STEP 2:
- writing-plans
- rust
- structure-codebase
- test-driven-development
- media-pipeline-engineering
- security-and-hardening
- gpui-kit
- gpui-kit-design-guides
- gpui-video-timeline
- diff-type-subagents

## STEP 3:
- using-git-worktrees

## STEP 4:
- subagent-driven-development
- diff-type-subagents
- test-driven-development
- rust
- media-pipeline-engineering
- security-and-hardening
- gpui-kit
- structure-codebase
- verification-before-completion

## ADDED TO CHOOSEN SKILLS FOR THIS TASK (found missing at Step 4)
- sqlite --- failure kind column and the safe migration of jobs.db (Task 2.5)
- ffmpeg --- build, probe and verify FFmpeg/FFprobe and encoders (Tasks 1.4 to 1.7)
- rust-async-patterns --- job runner pre-flight check and queue updates (Tasks 2.5 to 2.7)
- dispatching-parallel-agents --- parallel groups of delegated tasks under diff-type-subagents

## STEP 4 (added after review):
- using-git-worktrees
- systematic-debugging
- web-research
- gpui-kit-design-guides
- gpui-video-timeline
- durable-local-jobs
- sqlite
- ffmpeg
- rust-async-patterns
- dispatching-parallel-agents

## PHASE 2 (2026-11-28), STEP 3:
- using-git-worktrees

## PHASE 2 (2026-11-28), STEP 2 (amend the plan with the owner's macOS notes):
- writing-plans
- test-driven-development
- rust
- gpui-kit
- gpui-kit-design-guides
- structure-codebase

## PHASE 2 (2026-11-28), STEP 2 result:
- Plan amended after the owner's approval: Task 2.9a (quit and reopen), Task 2.9b (test matrix), Task 3.2b (uninstall, splash), one global constraint, Review Focus 8.

## PHASE 2 (2026-11-28), STEP 4 (execution method chosen by the owner: subagent-driven):
- subagent-driven-development
- diff-type-subagents
- dispatching-parallel-agents
- test-driven-development
- rust
- rust-async-patterns
- gpui-kit
- gpui-kit-design-guides
- gpui-video-timeline
- durable-local-jobs
- sqlite
- media-pipeline-engineering
- structure-codebase
- verification-before-completion

## PHASE 2b + 3 (2026-11-29), CHOOSEN SKILLS FOR THIS TASK (one release for both, owner request 2026-11-29)
- using-superpowers --- Step 0, workflow order and gates
- select-skills-usp --- record skills and get confirmation before each step
- diff-type-subagents --- delegate research, tasks and review to workers of other vendors; orchestrator reviews
- brainstorming --- Step 1, scope of Phase 2b (plain wording) and Phase 3 (uninstall, splash window, sound), one combined release
- web-research --- uninstall on macOS/Windows/Ubuntu, splash window in GPUI, audio playback in GPUI (research before design)
- systematic-debugging --- sound bug: reproduce first, then find root cause
- business-analyst --- plain-language wording rules and acceptance criteria
- gpui-kit --- splash window, dialogs, texts in the GPUI UI
- gpui-kit-design-guides --- interface copy, splash window design
- gpui-video-timeline --- preview audio playback
- media-pipeline-engineering --- audio path of preview and export
- rust --- Rust crates changes
- rust-async-patterns --- audio and start-up work off the UI thread
- durable-local-jobs --- job texts and error reasons wording
- sqlite --- only if uninstall "delete user data" touches jobs.db
- security-and-hardening --- uninstall deletes files: path guards
- ffmpeg --- audio checks of the pipeline
- structure-codebase --- where splash, uninstall, sound and wording code belong
- writing-plans --- Step 2
- using-git-worktrees --- Step 3, isolated branch
- subagent-driven-development --- Step 4, execution option
- executing-plans --- Step 4, execution option
- dispatching-parallel-agents --- parallel groups under diff-type-subagents
- test-driven-development --- Step 4
- verification-before-completion --- Step 5
- requesting-code-review --- Step 6
- receiving-code-review --- Step 6, reviewer findings
- finishing-a-development-branch --- Step 7

## PHASE 2b + 3 (2026-11-29), STEP 1:
- brainstorming
- web-research
- systematic-debugging
- business-analyst
- structure-codebase

## PHASE 2b + 3 (2026-11-29), STEP 2 (spec approved by the owner; write the plan):
- writing-plans
- test-driven-development
- rust
- gpui-kit
- gpui-kit-design-guides
- structure-codebase
- security-and-hardening
- media-pipeline-engineering
- ffmpeg
- sqlite

## PHASE 2b + 3 (2026-11-29), STEP 2 result:
- Plan written: docs/superpowers/plans/2026-11-29-phase-2b-3.md (12 tasks). Owner approved the plan and chose NATIVE execution (executing-plans, no workers; diff-type-subagents not used for execution).

## PHASE 2b + 3 (2026-11-29), STEP 3:
- using-git-worktrees

## PHASE 2b + 3 (2026-11-29), STEP 3 result:
- Owner skipped using-git-worktrees and used this checkout: fetch --prune ok, main already equal to origin/main (fdc19cb, pull had nothing to do), local branch `main` renamed to `fix/phase-2b-3-wording-sound-uninstall`. No worktree created.

## PHASE 2b + 3 (2026-11-29), STEP 4 (native execution chosen by the owner):
- executing-plans
- test-driven-development
- rust
- gpui-kit
- gpui-kit-design-guides
- security-and-hardening
- media-pipeline-engineering
- ffmpeg
- sqlite
- structure-codebase
- verification-before-completion

## PHASE 2b + 3 (2026-11-29), STEP 4 (added after the owner said the list was missing items):
- systematic-debugging --- Task 4 and 3: a CI audio check failure or a red test gets a root cause before any fix
- rust-async-patterns --- Tasks 7 and 9: waiting for the app process to exit, splash timer, no blocking of the UI thread
- gpui-video-timeline --- Task 5: preview.rs stores the audio report after load and first Play
- durable-local-jobs --- Task 8: uninstall while exports are running
- web-research --- Tasks 4, 7 and 9: official docs for NSIS silent uninstall, Finder move to Trash, GPUI window options, mpv audio properties
