# Release notes

Notable changes in recent Hex Air releases, newest first. Each release names the official
[Hex](https://github.com/anomalyco/hex) release it is built on.

## 0.0.2 · Dec 8, 2026

**Based on [Hex 3.7.0](https://github.com/anomalyco/hex/releases/tag/v3.7.0).** Everything in that release is included. The changes below are what Hex Air adds.

### ✨ New this release

- Switch between cloud speech models from the menu bar. Open **Speech Model** and choose one; the next dictation uses it.
- Save several cloud models, even from different providers. Open **Settings → General → Cloud transcription**, then choose **Cloud profile → Add profile…**. The model you already set up stays as your first profile.
- Keep a separate language for each cloud profile, such as auto-detect for one and English for another.
- Delete a cloud profile you no longer need. Select it under **Cloud profile** and choose **Delete**. The profile in use can't be deleted until you switch to another, and the server's API key stays in your Keychain.

### ⚡ Better than before

- Switching cloud models while you dictate or record a meeting is refused with a reason, so a recording never goes to a server you didn't start it with.
- **Save and use** stays in view when the window is small.

### 🔧 Fixes and reliability

- **Speech Model** in the menu bar now shows the cloud model you use, with a checkmark. Before, cloud models were missing from the list.

### 📌 Good to know

- To update, quit Hex Air and replace it in your Applications folder. Your settings, history, and permissions stay.
- Profiles on the same server share one API key.
- This build is signed but not notarized by Apple. If macOS blocks it the first time, choose **Open Anyway** in **System Settings → Privacy & Security**.

## 0.0.1 · Dec 7, 2026

**Based on [Hex 3.7.0](https://github.com/anomalyco/hex/releases/tag/v3.7.0).** Everything in that release is included. The changes below are what Hex Air adds.

### ✨ New this release

- Dictate with a cloud speech model through your own API. Open **Settings → General → Cloud transcription**, enter a base URL, API key, and model ID, then choose **Save and use**.
- Connect through `OpenAI Compatible`, for any server with an `/audio/transcriptions` endpoint, or `Vercel AI Gateway`, for the transcription models the gateway lists.
- Mix languages in one sentence, such as Chinese and English, by leaving **Language** on auto-detect with a model that supports it.
- Choose **Test** to check the address, key, and model before you save them.
- Choose cloud or local the first time you open the app. With a cloud model, you don't have to download a local speech model.
- Transcribe audio and video files with the same cloud model by running `"/Applications/Hex Air.app/Contents/MacOS/hex" transcribe <FILE>`.
- Keep Hex Air and Hex on the same Mac. Hex Air has its own name, settings, history, and permissions.

### ⚡ Better than before

- Dictating with a cloud model takes about 40 MB less memory, because the GPU speech engine starts only when you use a local model.

### 📌 Good to know

- Requires a Mac with Apple silicon and macOS 15 or later.
- While a cloud model is selected, dictation and meeting audio goes to the server you set up. Your API key stays in the macOS Keychain.
- This build is signed but not notarized by Apple. If macOS blocks it the first time, choose **Open Anyway** in **System Settings → Privacy & Security**.
- Hex Air doesn't update itself yet. Download new versions from the Releases page.
