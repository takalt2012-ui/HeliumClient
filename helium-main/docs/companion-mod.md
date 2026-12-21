# Companion Mod download button

The owner page (the sheet that asks you to sign in or play offline) can show a **Companion Mod**
button beside **Proceed with download**. **Proceed with download** is not changed. The Companion
Mod button's text, description, file name, link and checksum are read from a file you edit:
no AI and no new launcher are needed. Without the file there is no button.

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
  "button": "Download Companion Mod",
  "description": "The Helium Companion mod (26.4.jar), saved to your Downloads folder.",
  "file_name": "26.4.jar",
  "url": "https://drive.google.com/uc?export=download&id=18QOtEET8Wwe1z48Hk1M7a6e42USXUwSm",
  "sha256": "the 64 hex digits of the real file's SHA-256"
}
```

| Key | Meaning |
|---|---|
| `button` | The button's text. Required. |
| `description` | A line under the buttons. Optional. |
| `file_name` | The name saved in your Downloads folder. Letters, digits, `.`, `_`, `-` only; it must end in `.jar`. |
| `url` | An `https://` link. A Google Drive share link (`/file/d/ID/view`, `open?id=ID`, `uc?id=ID`) is turned into the download link for you. |
| `sha256` | The file's SHA-256, 64 hex digits. Required. |

Other keys are an error (this catches typos).

## The SHA-256

The download is kept only if it is a JAR whose SHA-256 is the one written here, so the hash must
come from the real file, never guessed. Download the file once yourself, then:

* Windows (PowerShell or Command Prompt): `certutil -hashfile 26.4.jar SHA256`
* macOS: `shasum -a 256 26.4.jar`
* Linux: `sha256sum 26.4.jar`

Paste the 64 digits into `"sha256"`. When the file at the link changes, the hash changes, and the
button refuses the new file until you update the hash. That is the point: it keeps a swapped file
from being saved.

## When it does not show or fails

* Not there at all: the file is missing, or in the wrong folder.
* A line under the buttons says **Companion Mod button is off: …**: the file exists but a key is
  wrong, and the line says which.
* "The link did not give a JAR file": Google Drive sent a web page. The file must be shared with
  "Anyone with the link".
* "The download's checksum does not match": the file at the link is not the one the hash is for.
* A Google Drive link to a very large file can ask for a confirmation page; this download is
  limited to 256 MB and expects a JAR.
