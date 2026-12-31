# Composer prompt vectors

`gen.ts` drives the PWA's own composer code over a fixed set of drafts and writes what each one sends to `feature/chat/src/androidHostTest/resources/composer/vectors.json`. `ComposerVectorsTest` makes the same picks in the phone's draft and compares the result block by block.

Files and folders are picked by the `@` menu handler itself (`useComposerMentions().select`). The sends come from `useChatComposer().buildPromptParts` and `buildComposerSend` (`src/renderer/components/chat`), the retries from `retryWireBlocks` (`src/renderer/lib/composer/retry-wire.ts`), and the readable forms from the queue preview and the message Copy action.

Run it from the repository root after `bun install`.

```sh
bun apps/android/tools/composer-vectors/gen.ts          # rewrite vectors.json
bun apps/android/tools/composer-vectors/gen.ts --check  # exit 1 when vectors.json is stale
```

The `Android parity` workflow runs `--check`, so a change to the PWA composer's wire or token format fails until the vectors are regenerated and the Kotlin port matches them again.
