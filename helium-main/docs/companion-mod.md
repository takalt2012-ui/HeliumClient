# Companion Mod download button

The owner page (the sheet that asks you to sign in or play offline) shows a **Companion Mod**
button where **Proceed with download** used to be. It works as it is: it downloads `26.4.jar` to
your Downloads folder. To change its text, description, file name, link or checksum, write a file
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
  "button": "Download Companion Mod",
  "description": "Downloads 26.4.jar to your Downloads folder.",
  "file_name": "26.4.jar",
  "url": "https://drive.google.com/uc?export=download&id=18QOtEET8Wwe1z48Hk1M7a6e42USXUwSm",
  "sha256": ""
}
```

| Key | Meaning |
|---|---|
| `button` | The button's text. Required. |
| `description` | A line under the buttons. Optional. |
| `file_name` | The name saved in your Downloads folder. Letters, digits, `.`, `_`, `-` only; it must end in `.jar`. |
| `url` | An `https://` link. A Google Drive share link (`/file/d/ID/view`, `open?id=ID`, `uc?id=ID`) is turned into the download link for you. |
| `sha256` | The file's SHA-256, 64 hex digits, or `""` for none. Optional. |

Other keys are an error (this catches typos).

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
* A line under the buttons says **Companion Mod button is off: …**: the file exists but a key is
  wrong, and the line says which.
* "The link did not give a JAR file": Google Drive sent a web page. The file must be shared with
  "Anyone with the link".
* "The download's checksum does not match": the file at the link is not the one the hash is for.
* A Google Drive link to a very large file can ask for a confirmation page; this download is
  limited to 256 MB and expects a JAR.

## Choosing a JAR when setting up

Beside **Use an existing Minecraft folder** there is an optional **Choose a JAR file…** button. A
folder dialog can only show folders, so the JAR has its own file dialog. A JAR inside
`.minecraft/versions/<version>/` (or lying in a Minecraft folder) selects that Minecraft folder.
A JAR on its own, such as one in Downloads, is not enough: the game also needs the libraries and
assets of a Minecraft folder, and the launcher only downloads those for a Microsoft account that
owns Java Edition.
