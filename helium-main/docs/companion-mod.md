# Download JAR button

The owner page (the sheet that asks you to sign in or play offline) shows a **Download JAR**
button where **Proceed with download** used to be. It works as it is: it downloads a Google Drive
folder, subfolders included, to `Helium client` in your Downloads folder. To change its text, description, file name, link or checksum, write a file
(below): no AI and no new launcher are needed. Without the file the built-in values are used.

## Where the file goes

Name it `companion-mod.json` and put it in the launcher's data folder:

| System | Default place |
|---|---|
| Windows | `%APPDATA%\helium-launcher\companion-mod.json` |
| macOS | `~/Library/Application Support/helium-launcher/companion-mod.json` |
| Linux | `~/.local/share/helium-launcher/companion-mod.json` |

If you moved Helium's data folder, use the `launcher` folder there instead. To keep it somewhere
else, set the environment variable `HELIUM_COMPANION_MOD_CONFIG` to the file's full path.

The launcher reads it once when it starts, so **restart the launcher after changing it**.

## The file

Copy `launcher/companion-mod.example.json` and change what you need:

```json
{
  "button": "Download",
  "description": "",
  "file_name": "Helium client",
  "url": "https://drive.google.com/drive/folders/1Lw96EpZ-UWf5uLPC1DPUZOt51lWBa0hN",
  "sha256": ""
}
```

| Key | Meaning |
|---|---|
| `button` | The button's text. Required. |
| `description` | A line under the buttons. Optional. |
| `file_name` | The name saved in your Downloads folder. Letters, digits, `.`, `_`, `-` only; for a single file it must end in `.jar`. For a folder link it is the folder's name. |
| `url` | An `https://` link. A Google Drive share link (`/file/d/ID/view`, `open?id=ID`, `uc?id=ID`) is turned into the download link for you. |
| `sha256` | The file's SHA-256, 64 hex digits, or `""` for none. Optional. |

Other keys are an error (this catches typos).

## Folders

A `drive/folders/ID` link downloads everything in the folder. The folder and its files must be shared
with "Anyone with the link"; no API key is used. Google Docs, Sheets and shortcuts are skipped. It
stops at the first failure; downloading again replaces the files already there. The limits are 4 GB
a file, 20 GB and 20,000 files in all, and `"sha256"` must be `""`.

## The SHA-256

With `"sha256": ""` (the built-in setting) the download is kept if it is a JAR, and the launcher
says it was not checked against a hash. With a hash, the download is kept only if its SHA-256 is
that one. The hash must come from the real file, never guessed. Download the file once yourself, then:

* Windows (PowerShell or Command Prompt): `certutil -hashfile 26.4.jar SHA256`
* macOS: `shasum -a 256 26.4.jar`
* Linux: `sha256sum 26.4.jar`

Paste the 64 digits into `"sha256"`. When the file at the link changes, the hash changes, and the
button refuses the new file until you update the hash. That is the point: it keeps a swapped file
from being saved.

## When it does not show or fails

* The button is hidden only when `companion-mod.json` exists and is wrong (see next point).
* A line under the buttons says **Download JAR button is off: …**: the file exists but a key is
  wrong, and the line says which.
* "The link did not give a JAR file": Google Drive sent a web page. The file must be shared with
  "Anyone with the link".
* "The download's checksum does not match": the file at the link is not the one the hash is for.
* A Google Drive link to a very large file can ask for a confirmation page; this download is
  limited to 256 MB and expects a JAR.

## Choosing a JAR when setting up

**Choose a Minecraft JAR file…** opens a file dialog. A JAR inside `.minecraft/versions/<version>/`
selects that Minecraft folder. A copy of the JAR lying elsewhere, such as in Downloads, selects your
installed Minecraft in the default folder when it has that version complete. Otherwise the launcher
says what is missing: a JAR alone is not an installation, and the launcher only downloads the missing
libraries and assets for a Microsoft account that owns Java Edition.
