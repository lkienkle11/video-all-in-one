# Clean machine tester checklist

Handoff file of this phase: .context/<date>-phase-2b-3-handoff.md (this build carries the open Phase 1, 2, 2b and 3 rows in one round)

Use a clean machine or virtual machine for the operating system you are checking. Record the app build and machine details in the handoff file. For each item, mark Pass, Fail or Not run and add a note when useful.

## macOS Apple silicon

| Phase | What to do | What you should see | Result and note |
|---|---|---|---|
| 1 | Install and open the development build. Follow the README steps for the macOS first-run warning. | The development app opens after the warning is cleared. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Check the app icon, then try to make the window smaller than 960 x 600. | The app icon is shown and the window stays at least 960 x 600. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | With no FFmpeg installed on the machine, add a short video and export a Fast cut and a Precise cut. | The app uses its bundled FFmpeg and both exports finish. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put another FFmpeg version on `PATH`, then add a video and export. | The app still works and uses its bundled FFmpeg. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Remove the bundled `ffmpeg` from the app and open it. | The app says “installation is incomplete”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Install the development and production builds side by side. Check their names and data, then uninstall the development build. | Names and data stay separate; uninstall leaves nothing in the development app's install folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | From the previous released production version, update in the app to the new production build. | The new build opens with the existing data and settings intact. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Start an export, open the update dialog, choose “Update after they finish”, and let the export finish. Repeat with another export and choose “Update now and stop them”. | The dialog reports the number of queued or running exports; the first update waits for the export, and the second stops it and updates. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Open data copied from a newer version with an older app version. | A window shows a plain sentence explaining that the data folder could not be opened and shows the data folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Leave little free disk space, then update. | The update fails clearly and the old version still works. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put the app in a folder that is not writable, then update. | The app shows the downloaded file for a manual install. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Add a video; check the file filter and folder dialog. | The file filter and folder dialog work. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Use each “set from preview” button. | Each button sets the value from the preview. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a save folder that cannot be written to. Check immediately, focus the window again, press Export, and queue a job. | Each check point reports that the folder cannot be written to; the export error appears as a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a writable save folder, delete it, then export. | The folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Run a batch with several failures. | One toast appears; the failure details are in the queue. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Check a queued video. | The queue shows the video name and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.1 | Rename an audio file with a video extension, then add it. | The app rejects the file and shows a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.2–2.3 | Open the system file dialog, then open the folder dialog after saving a folder. | The file dialog filters for video files; the folder dialog opens at the saved folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.4 | Trigger a success toast and an error toast. | Toasts appear at the top right; the success toast closes itself and the error toast stays visible. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.5–2.6 | Cause an export to fail, then inspect its error. | The failure shows a plain reason and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.7 | Export to an unwritable save folder, then delete a saved folder and export again. | The unwritable-folder failure is reported; the deleted folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.8 | Set the start and end values from the preview. | Both values match the current preview position. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9 | Use the app window at 960 x 600. | The window fits at that size and its controls remain usable. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9a | Close the window with the red button, reopen it from the Dock, then quit with Cmd+Q. Repeat Cmd+Q during an export. | The Dock icon shows the window again; Cmd+Q quits when idle and asks before quitting during an export. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2b | Read every screen and report any wording that is unclear. | Unclear wording is recorded in the handoff. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3 | Play a video that has sound in the preview and listen. If it is silent, open Settings, choose “Copy information for support” and paste the text into the note. | Preview sound plays clearly. If silent, the pasted text names the sound decoder and output. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | In Settings choose “Uninstall Video All-in-One…” with the box “Also delete my settings and export list” OFF, then confirm. | The app closes and moves the app to the Trash. The data folder `~/Library/Application Support/app.videoallinone` is still there. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Install again, open the app, choose “Uninstall Video All-in-One…”, tick the box and confirm. | The app closes, the app is removed and the data folder `~/Library/Application Support/app.videoallinone` is gone. Your own videos and exported files are untouched. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start an export, then choose “Uninstall Video All-in-One…”. Press “Keep the app”, then try again and confirm. | The window names the running exports. “Keep the app” changes nothing; confirming stops them and uninstalls. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start the app and watch the opening. | A small window with the app icon, the name and the version shows for about one second, then the main window opens. Opening the window again from the Dock after closing it with the red button does not show the splash again. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | With a stopwatch, time the first start after install, then a second start, from double-click to a usable window. Write both times in the note. | Times recorded. If the first start is much slower, the delay happens before the app begins and the splash cannot cover it. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | With an update available, press Later in the start-up window, start an export, then in Settings press Download and then Install. | The app waits (“Waiting for the exports to finish…”) and does not stop the export; it installs after the export ends. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Start a long Precise-cut export, quit with Cmd+Q and “Quit anyway”, then open Activity Monitor and search “ffmpeg”. | No ffmpeg process remains after a few seconds. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Start an export and choose Quit from the Dock icon (right-click, Quit). Known limit: the app may quit without asking. | Write down whether it asked. Either way no ffmpeg process should remain. | [ ] Pass [ ] Fail [ ] Not run — Note: |

## macOS Intel

| Phase | What to do | What you should see | Result and note |
|---|---|---|---|
| 1 | Install and open the development build. Follow the README steps for the macOS first-run warning. | The development app opens after the warning is cleared. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Check the app icon, then try to make the window smaller than 960 x 600. | The app icon is shown and the window stays at least 960 x 600. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | With no FFmpeg installed on the machine, add a short video and export a Fast cut and a Precise cut. | The app uses its bundled FFmpeg and both exports finish. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put another FFmpeg version on `PATH`, then add a video and export. | The app still works and uses its bundled FFmpeg. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Remove the bundled `ffmpeg` from the app and open it. | The app says “installation is incomplete”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Install the development and production builds side by side. Check their names and data, then uninstall the development build. | Names and data stay separate; uninstall leaves nothing in the development app's install folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | From the previous released production version, update in the app to the new production build. | The new build opens with the existing data and settings intact. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Start an export, open the update dialog, choose “Update after they finish”, and let the export finish. Repeat with another export and choose “Update now and stop them”. | The dialog reports the number of queued or running exports; the first update waits for the export, and the second stops it and updates. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Open data copied from a newer version with an older app version. | A window shows a plain sentence explaining that the data folder could not be opened and shows the data folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Leave little free disk space, then update. | The update fails clearly and the old version still works. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put the app in a folder that is not writable, then update. | The app shows the downloaded file for a manual install. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Add a video; check the file filter and folder dialog. | The file filter and folder dialog work. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Use each “set from preview” button. | Each button sets the value from the preview. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a save folder that cannot be written to. Check immediately, focus the window again, press Export, and queue a job. | Each check point reports that the folder cannot be written to; the export error appears as a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a writable save folder, delete it, then export. | The folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Run a batch with several failures. | One toast appears; the failure details are in the queue. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Check a queued video. | The queue shows the video name and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.1 | Rename an audio file with a video extension, then add it. | The app rejects the file and shows a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.2–2.3 | Open the system file dialog, then open the folder dialog after saving a folder. | The file dialog filters for video files; the folder dialog opens at the saved folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.4 | Trigger a success toast and an error toast. | Toasts appear at the top right; the success toast closes itself and the error toast stays visible. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.5–2.6 | Cause an export to fail, then inspect its error. | The failure shows a plain reason and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.7 | Export to an unwritable save folder, then delete a saved folder and export again. | The unwritable-folder failure is reported; the deleted folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.8 | Set the start and end values from the preview. | Both values match the current preview position. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9 | Use the app window at 960 x 600. | The window fits at that size and its controls remain usable. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9a | Close the window with the red button, reopen it from the Dock, then quit with Cmd+Q. Repeat Cmd+Q during an export. | The Dock icon shows the window again; Cmd+Q quits when idle and asks before quitting during an export. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2b | Read every screen and report any wording that is unclear. | Unclear wording is recorded in the handoff. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3 | Play a video that has sound in the preview and listen. If it is silent, open Settings, choose “Copy information for support” and paste the text into the note. | Preview sound plays clearly. If silent, the pasted text names the sound decoder and output. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | In Settings choose “Uninstall Video All-in-One…” with the box “Also delete my settings and export list” OFF, then confirm. | The app closes and moves the app to the Trash. The data folder `~/Library/Application Support/app.videoallinone` is still there. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Install again, open the app, choose “Uninstall Video All-in-One…”, tick the box and confirm. | The app closes, the app is removed and the data folder `~/Library/Application Support/app.videoallinone` is gone. Your own videos and exported files are untouched. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start an export, then choose “Uninstall Video All-in-One…”. Press “Keep the app”, then try again and confirm. | The window names the running exports. “Keep the app” changes nothing; confirming stops them and uninstalls. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start the app and watch the opening. | A small window with the app icon, the name and the version shows for about one second, then the main window opens. Opening the window again from the Dock after closing it with the red button does not show the splash again. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | With a stopwatch, time the first start after install, then a second start, from double-click to a usable window. Write both times in the note. | Times recorded. If the first start is much slower, the delay happens before the app begins and the splash cannot cover it. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | With an update available, press Later in the start-up window, start an export, then in Settings press Download and then Install. | The app waits (“Waiting for the exports to finish…”) and does not stop the export; it installs after the export ends. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Start a long Precise-cut export, quit with Cmd+Q and “Quit anyway”, then open Activity Monitor and search “ffmpeg”. | No ffmpeg process remains after a few seconds. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Start an export and choose Quit from the Dock icon (right-click, Quit). Known limit: the app may quit without asking. | Write down whether it asked. Either way no ffmpeg process should remain. | [ ] Pass [ ] Fail [ ] Not run — Note: |

## Windows 10 or later

| Phase | What to do | What you should see | Result and note |
|---|---|---|---|
| 1 | Install and open the development build. Follow the README steps for the Windows first-run warning. | The development app opens after the warning is cleared, with no console window. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Check the app icon, then try to make the window smaller than 960 x 600. | The app icon is shown and the window stays at least 960 x 600. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | With no FFmpeg installed on the machine, add a short video and export a Fast cut and a Precise cut. | The app uses its bundled FFmpeg and both exports finish. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put another FFmpeg version on `PATH`, then add a video and export. | The app still works and uses its bundled FFmpeg. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Remove the bundled `ffmpeg` from the install folder and open the app. | The app says “installation is incomplete”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Export a Precise cut. | Precise cut works with `h264_mf` or OpenH264, as built. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Install the development and production builds side by side. Check their names and data, then uninstall the development build. | Names and data stay separate; uninstall leaves nothing in the development app's install folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | From the previous released production version, update in the app to the new production build. | The new build opens with the existing data and settings intact. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Start an export, open the update dialog, choose “Update after they finish”, and let the export finish. Repeat with another export and choose “Update now and stop them”. | The dialog reports the number of queued or running exports; the first update waits for the export, and the second stops it and updates. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Open data copied from a newer version with an older app version. | A window shows a plain sentence explaining that the data folder could not be opened and shows the data folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Leave little free disk space, then update. | The update fails clearly and the old version still works. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Update while the app is open. On a build that renames a DLL, check `<install folder>\bin` after the update. | The update completes and no old DLL remains in `bin`. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Force a failure in the middle of an update, for example by locking one file with another program. | The old files are restored and the app shows “The last update did not finish”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Add a video; check the file filter and folder dialog. | The file filter and folder dialog work. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Use each “set from preview” button. | Each button sets the value from the preview. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a save folder that cannot be written to. Check immediately, focus the window again, press Export, and queue a job. | Each check point reports that the folder cannot be written to; the export error appears as a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a writable save folder, delete it, then export. | The folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a folder protected by Controlled folder access and export there. | The app reports the write failure. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Run a batch with several failures. | One toast appears; the failure details are in the queue. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Check a queued video. | The queue shows the video name and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.1 | Rename an audio file with a video extension, then add it. | The app rejects the file and shows a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.2–2.3 | Open the system file dialog, then open the folder dialog after saving a folder. | The file dialog filters for video files; the folder dialog opens at the saved folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.4 | Trigger a success toast and an error toast. | Toasts appear at the top right; the success toast closes itself and the error toast stays visible. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.5–2.6 | Cause an export to fail, then inspect its error. | The failure shows a plain reason and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.7 | Export to an unwritable save folder, then delete a saved folder and export again. | The unwritable-folder failure is reported; the deleted folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.8 | Set the start and end values from the preview. | Both values match the current preview position. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9 | Use the app window at 960 x 600. | The window fits at that size and its controls remain usable. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9a | Close the window. Repeat while an export is running. | Closing quits when idle and asks before quitting during an export. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2b | Read every screen and report any wording that is unclear. | Unclear wording is recorded in the handoff. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3 | Play a video that has sound in the preview and listen. If it is silent, open Settings, choose “Copy information for support” and paste the text into the note. | Preview sound plays clearly. If silent, the pasted text names the sound decoder and output. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | In Settings choose “Uninstall Video All-in-One…” with the box “Also delete my settings and export list” OFF, then confirm. | The app closes and runs the uninstaller without a window and removes the app from Settings > Apps. The data folder `%APPDATA%\app.videoallinone` is still there. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Install again, open the app, choose “Uninstall Video All-in-One…”, tick the box and confirm. | The app closes, the app is removed and the data folder `%APPDATA%\app.videoallinone` is gone. Your own videos and exported files are untouched. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start an export, then choose “Uninstall Video All-in-One…”. Press “Keep the app”, then try again and confirm. | The window names the running exports. “Keep the app” changes nothing; confirming stops them and uninstalls. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start the app and watch the opening. | A small window with the app icon, the name and the version shows for about one second, then the main window opens. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | With a stopwatch, time the first start after install, then a second start, from double-click to a usable window. Write both times in the note. | Times recorded. If the first start is much slower, the delay happens before the app begins and the splash cannot cover it. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | With an update available, press Later in the start-up window, start an export, then in Settings press Download and then Install. | The app waits (“Waiting for the exports to finish…”) and does not stop the export; it installs after the export ends. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Add a video and run an export. | No black console window opens at any time (for adding the video, exporting or cleaning up). | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | After a failed update (the app says the last update did not finish), update again. | The second update is not blocked; the folder `.previous` in the install folder is gone after a restore. | [ ] Pass [ ] Fail [ ] Not run — Note: |

## Ubuntu 22.04

| Phase | What to do | What you should see | Result and note |
|---|---|---|---|
| 1 | Install and open the development build. | The development app opens. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Check the app icon, then try to make the window smaller than 960 x 600. | The app icon is shown and the window stays at least 960 x 600. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | With no FFmpeg installed on the machine, add a short video and export a Fast cut and a Precise cut. | The app uses its bundled FFmpeg and both exports finish. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Put another FFmpeg version on `PATH`, then add a video and export. | The app still works and uses its bundled FFmpeg. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Remove the bundled `ffmpeg` from the install folder and open the app. | The app says “installation is incomplete”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Install the development and production builds side by side. Check their names and data, then uninstall the development build. | Names and data stay separate; uninstall leaves nothing in the development app's install folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | From the previous released production version, update in the app to the new production build. | The new build opens with the existing data and settings intact. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Start an export, open the update dialog, choose “Update after they finish”, and let the export finish. Repeat with another export and choose “Update now and stop them”. | The dialog reports the number of queued or running exports; the first update waits for the export, and the second stops it and updates. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Open data copied from a newer version with an older app version. | A window shows a plain sentence explaining that the data folder could not be opened and shows the data folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Leave little free disk space, then update. | The update fails clearly and the old version still works. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 1 | Update when the new package adds a dependency that is not installed; remove that dependency first. | The update installs the missing dependency and completes. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Add a video; check the file filter and folder dialog. | The file filter and folder dialog work. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Use each “set from preview” button. | Each button sets the value from the preview. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a save folder that cannot be written to. Check immediately, focus the window again, press Export, and queue a job. | Each check point reports that the folder cannot be written to; the export error appears as a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Choose a writable save folder, delete it, then export. | The folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Run a batch with several failures. | One toast appears; the failure details are in the queue. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2 | Check a queued video. | The queue shows the video name and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.1 | Rename an audio file with a video extension, then add it. | The app rejects the file and shows a toast. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.2–2.3 | Open the system file dialog, then open the folder dialog after saving a folder. | The file dialog filters for video files; the folder dialog opens at the saved folder. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.4 | Trigger a success toast and an error toast. | Toasts appear at the top right; the success toast closes itself and the error toast stays visible. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.5–2.6 | Cause an export to fail, then inspect its error. | The failure shows a plain reason and “Copy details”. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.7 | Export to an unwritable save folder, then delete a saved folder and export again. | The unwritable-folder failure is reported; the deleted folder is recreated and an Info toast appears. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.8 | Set the start and end values from the preview. | Both values match the current preview position. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9 | Use the app window at 960 x 600. | The window fits at that size and its controls remain usable. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2.9a | Close the window. Repeat while an export is running. | Closing quits when idle and asks before quitting during an export. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 2b | Read every screen and report any wording that is unclear. | Unclear wording is recorded in the handoff. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3 | Play a video that has sound in the preview and listen. If it is silent, open Settings, choose “Copy information for support” and paste the text into the note. | Preview sound plays clearly. If silent, the pasted text names the sound decoder and output. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | In Settings choose “Uninstall Video All-in-One…” with the box “Also delete my settings and export list” OFF, then confirm. | The app closes and asks for your password, then removes the package (check with `dpkg -l video-all-in-one`). The data folder `~/.local/share/app.videoallinone` is still there. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Install again, open the app, choose “Uninstall Video All-in-One…”, tick the box and confirm. | The app closes, the app is removed and the data folder `~/.local/share/app.videoallinone` is gone. Your own videos and exported files are untouched. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start an export, then choose “Uninstall Video All-in-One…”. Press “Keep the app”, then try again and confirm. | The window names the running exports. “Keep the app” changes nothing; confirming stops them and uninstalls. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | Start the app and watch the opening. | A small window with the app icon, the name and the version shows for about one second, then the main window opens. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| 3.2b | With a stopwatch, time the first start after install, then a second start, from double-click to a usable window. Write both times in the note. | Times recorded. If the first start is much slower, the delay happens before the app begins and the splash cannot cover it. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | With an update available, press Later in the start-up window, start an export, then in Settings press Download and then Install. | The app waits (“Waiting for the exports to finish…”) and does not stop the export; it installs after the export ends. | [ ] Pass [ ] Fail [ ] Not run — Note: |
| Review | Open the app and look at the dock or taskbar icon. | The window shows the app icon, not a generic one. | [ ] Pass [ ] Fail [ ] Not run — Note: |
