// Enter the OpenAI API key in a terminal. Nothing is shown while you type or paste.
//   node tools/openai-image-mcp/set-key.mjs           save or replace the key, then check it with OpenAI
//   node tools/openai-image-mcp/set-key.mjs --check   check the saved key without changing it
//   node tools/openai-image-mcp/set-key.mjs --remove  delete the saved key
import OpenAI from "openai";
import { TARGET, deleteKey, readKey, writeKey } from "./credential.mjs";

function hiddenLine(prompt) {
  return new Promise((resolve, reject) => {
    const input = process.stdin;
    if (!input.isTTY) return reject(Error("Run this in an interactive terminal."));
    process.stdout.write(prompt);
    let value = "";
    input.setRawMode(true);
    input.resume();
    input.setEncoding("utf8");
    const done = (error) => {
      input.setRawMode(false);
      input.pause();
      input.removeListener("data", onData);
      process.stdout.write("\n");
      error ? reject(error) : resolve(value.trim());
    };
    const onData = (chunk) => {
      for (const char of chunk) {
        if (char === "\r" || char === "\n") return done();
        if (char === "\u0003") return done(Error("Cancelled."));
        if (char === "\u0008" || char === "\u007f") value = value.slice(0, -1);
        else if (char >= " ") value += char;
      }
    };
    input.on("data", onData);
  });
}

// Listing models costs nothing and proves the key works.
async function check(key) {
  const ids = [];
  for await (const model of new OpenAI({ apiKey: key }).models.list()) ids.push(model.id);
  const images = ids.filter(id => id.startsWith("gpt-image")).sort();
  console.log(`OpenAI accepted the key. Image models: ${images.join(", ") || "none on this account"}`);
}

try {
  if (process.argv.includes("--remove")) {
    console.log(await deleteKey() ? `Deleted "${TARGET}" from Windows Credential Manager.` : "No saved key to delete.");
  } else if (process.argv.includes("--check")) {
    const key = await readKey();
    if (!key) throw Error("No key saved yet. Run this script without --check to enter one.");
    await check(key);
  } else {
    const key = await hiddenLine("Paste your OpenAI API key and press Enter (hidden): ");
    if (!key) throw Error("No key entered. Nothing was saved.");
    // A rejected key is not saved. If OpenAI cannot be reached, the key is saved and can be checked later.
    try {
      await check(key);
    } catch (error) {
      if (error.status) throw error;
      console.log(`Could not reach OpenAI (${error.message}). Saving anyway; check later with --check.`);
    }
    await writeKey(key);
    console.log(`Saved as "${TARGET}" in Windows Credential Manager.`);
  }
} catch (error) {
  console.error(error.status === 401 ? "OpenAI rejected the key. Run the script again with the correct key." : error.message);
  process.exitCode = 1;
}
