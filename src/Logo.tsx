import apple from "./logos/apple.svg?raw";
import cerebras from "./logos/cerebras.svg?raw";
import claude from "./logos/claude.svg?raw";
import claudeCode from "./logos/claude-code.svg?raw";
import codex from "./logos/codex.svg?raw";
import deepgram from "./logos/deepgram.svg?raw";
import elevenlabs from "./logos/elevenlabs.svg?raw";
import github from "./logos/github.svg?raw";
import gemini from "./logos/gemini.svg?raw";
import groq from "./logos/groq.svg?raw";
import linux from "./logos/linux.svg?raw";
import lmstudio from "./logos/lmstudio.svg?raw";
import ollama from "./logos/ollama.svg?raw";
import opencode from "./logos/opencode.svg?raw";
import openai from "./logos/openai.svg?raw";
import openrouter from "./logos/openrouter.svg?raw";
import windows from "./logos/windows.svg?raw";
import youtube from "./logos/youtube.svg?raw";
import { Icon } from "./icons";
import { here } from "./os";

/** Official logos, from lobe-icons (MIT) and Simple Icons (CC0). The key is the provider id. */
const LOGOS: Record<string, string> = {
  system: here(apple, windows, linux), whisper: openai, anthropic: claude, "claude-code": claudeCode, codex, opencode,
  cerebras, deepgram, elevenlabs, gemini, github, groq, lmstudio, ollama, openai, openrouter, youtube,
};

export function Logo({ id, size = 20 }: { id: string; size?: number }) {
  const svg = LOGOS[id];
  const style = { width: size, height: size };
  if (!svg) return <span className="brandmark" style={style}><Icon name={id === "offline" ? "microphone" : "models"} size={size} /></span>;
  return <span className="brandmark" data-brand={id} style={style} aria-hidden dangerouslySetInnerHTML={{ __html: svg }} />;
}
