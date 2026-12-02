// MCP server: generate images with the OpenAI API and save them inside this project.
// The API key comes from Windows Credential Manager (enter it with set-key.mjs); it is never returned by a tool.
import { mkdir, stat, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import OpenAI from "openai";
import { z } from "zod";
import { readKey } from "./credential.mjs";

// Images may only be written under the project root (two levels up), never elsewhere on disk.
const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const SET_KEY = "node tools/openai-image-mcp/set-key.mjs";

let client = null;
async function openai() {
  if (client) return client;
  const key = await readKey();
  if (!key) throw Error(`No OpenAI API key is saved. In a terminal, run: ${SET_KEY}`);
  client = new OpenAI({ apiKey: key });
  return client;
}

async function imageModels() {
  const ids = [];
  for await (const model of (await openai()).models.list()) if (model.id.startsWith("gpt-image")) ids.push(model.id);
  return ids.sort();
}

// Newest plain gpt-image-N on the account (dated snapshots and named variants are left for explicit choice).
function newest(ids) {
  const plain = ids.filter(id => /^gpt-image-\d+(\.\d+)?$/.test(id));
  const version = id => Number(id.slice("gpt-image-".length));
  return plain.sort((a, b) => version(b) - version(a))[0] ?? ids[0] ?? null;
}

function insideProject(file) {
  const target = path.resolve(ROOT, file);
  const relative = path.relative(ROOT, target);
  if (!relative || relative.startsWith("..") || path.isAbsolute(relative)) throw Error(`Save images inside the project (${ROOT}).`);
  return target;
}

const failure = error => ({ isError: true, content: [{ type: "text",
  text: error.status === 401 ? `OpenAI rejected the saved key. Enter it again with: ${SET_KEY}` : String(error.message ?? error) }] });

const server = new McpServer({ name: "openai-image", version: "1.0.0" });

server.registerTool("image_models", {
  title: "List image models",
  description: "List the OpenAI image models this API key can use, and which one generate_image uses by default. Free.",
  inputSchema: {}
}, async () => {
  try {
    const ids = await imageModels();
    return { content: [{ type: "text", text: `Available: ${ids.join(", ") || "none"}\nDefault: ${newest(ids) ?? "none"}` }] };
  } catch (error) {
    return failure(error);
  }
});

server.registerTool("generate_image", {
  title: "Generate an image",
  description: "Generate one image with OpenAI and save it at a path inside the project. Each call is billed to the API key. " +
    "Returns the saved path; set preview to also return the image for viewing.",
  inputSchema: {
    prompt: z.string().min(1).describe("What to draw."),
    output: z.string().regex(/\.(png|webp|jpe?g)$/i).describe("Project-relative file path, e.g. .local/art/cards/bash.webp"),
    model: z.string().optional().describe("Image model id; defaults to the newest gpt-image model on the account."),
    size: z.enum(["auto", "1024x1024", "1536x1024", "1024x1536"]).default("1024x1024"),
    quality: z.enum(["auto", "low", "medium", "high"]).default("medium"),
    background: z.enum(["auto", "opaque", "transparent"]).default("auto"),
    overwrite: z.boolean().default(false).describe("Replace an existing file at output."),
    preview: z.boolean().default(false).describe("Also return the image so it can be looked at.")
  }
}, async ({ prompt, output, model, size, quality, background, overwrite, preview }) => {
  try {
    const target = insideProject(output);
    if (!overwrite && await stat(target).then(() => true, () => false)) throw Error(`${output} already exists. Pass overwrite to replace it.`);
    const chosen = model ?? newest(await imageModels());
    if (!chosen) throw Error("This API key has no gpt-image model available.");
    const format = path.extname(target).slice(1).toLowerCase().replace("jpg", "jpeg");
    const result = await (await openai()).images.generate({ model: chosen, prompt, size, quality, background, output_format: format, n: 1 });
    const data = result.data?.[0]?.b64_json;
    if (!data) throw Error("OpenAI returned no image data.");
    await mkdir(path.dirname(target), { recursive: true });
    await writeFile(target, Buffer.from(data, "base64"));
    const usage = result.usage ? ` · tokens in ${result.usage.input_tokens}, out ${result.usage.output_tokens}` : "";
    const content = [{ type: "text", text: `Saved ${path.relative(ROOT, target)} (${chosen}, ${result.size ?? size}, ${result.quality ?? quality})${usage}` }];
    if (preview) content.push({ type: "image", data, mimeType: "image/" + format });
    return { content };
  } catch (error) {
    return failure(error);
  }
});

await server.connect(new StdioServerTransport());
