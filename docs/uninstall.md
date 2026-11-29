# Uninstalling Video All-in-One

Use **Settings → Uninstall Video All-in-One…** inside the app. It closes the app and removes it. A box says “Also delete my settings and export list”; it is off by default. Your videos and the files you exported are never touched.

If the app does not open, remove it by hand as below.

## Where the app keeps your settings and export list

| System | Folder |
|---|---|
| macOS | `~/Library/Application Support/app.videoallinone` |
| Windows | `%APPDATA%\app.videoallinone` |
| Ubuntu | `~/.local/share/app.videoallinone` |

The development build uses `app.videoallinone.dev` in the same place. Delete the folder only if you do not want the settings and the list of past exports any more.

## macOS

1. Quit the app.
2. Drag **Video All-in-One** from Applications to the Trash.
3. Optional: delete the settings folder above.

## Windows

1. Open **Settings → Apps → Installed apps**, find **Video All-in-One** and choose **Uninstall**.
2. Optional: delete the settings folder above.

## Ubuntu

1. Quit the app.
2. Run `sudo apt-get remove video-all-in-one` (the development build is `video-all-in-one-dev`).
3. Optional: delete the settings folder above.

## How the in-app uninstall works (for testers and support)

The app checks that the folder it may delete is exactly its own settings folder (not a link, not a parent folder, and it must hold `jobs.db` or `settings.json`). It then starts a short helper and quits. The helper waits until the app has exited, deletes the settings folder if you ticked the box, and removes the app: on macOS it moves the app to the Trash, on Ubuntu it runs `pkexec apt-get remove -y <package>` (you are asked for your password), on Windows it starts the uninstaller without a window. If a check fails before the app quits (the data folder is not the right one, or the program is not inside a macOS app bundle), the app stays open and shows “Couldn’t start the uninstall. Nothing was removed.” If the helper fails after the app has quit, it writes the reason to `video-all-in-one-uninstall.log` in the system temporary folder; ask the customer to send that file. On macOS the app asks Finder to move itself to the Trash, so macOS may ask once for permission to control Finder.
