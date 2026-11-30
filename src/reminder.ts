import { currentLanguage } from "./i18n";
import type { Language } from "./i18n";

export class ReminderController {
  private timer: number | null = null;

  constructor(private readonly onFire?: (text: string) => void) {}

  configure(enabled: boolean, text: string, intervalMinutes: number): void {
    this.stop();
    if (!enabled) return;
    const minutes = Number.isFinite(intervalMinutes) ? Math.max(1, Math.floor(intervalMinutes)) : 1;
    const trimmed = text.trim();
    const intervalMs = minutes * 60_000;
    const schedule = () => {
      this.timer = window.setTimeout(() => {
        try {
          if (trimmed) {
            this.onFire?.(trimmed);
            this.speak(trimmed);
          }
        } finally {
          schedule();
        }
      }, intervalMs);
    };
    schedule();
  }

  stop(): void {
    if (this.timer !== null) {
      window.clearTimeout(this.timer);
      this.timer = null;
    }
  }

  private speak(text: string): void {
    if (!text) return;
    const synth = window.speechSynthesis;
    if (!synth) return;
    const utterance = new SpeechSynthesisUtterance(text);
    const language = currentLanguage();
    utterance.lang = language;
    const voice = this.localVoice(synth, language);
    if (voice) utterance.voice = voice;
    synth.cancel();
    synth.speak(utterance);
  }

  private localVoice(synth: SpeechSynthesis, language: Language): SpeechSynthesisVoice | null {
    // Prefer installed local voices so reminder text never reaches an online TTS service.
    const voices = synth.getVoices().filter((voice) => voice.localService);
    const exact = language.toLowerCase();
    const family = exact.slice(0, 2);
    return voices.find((voice) => voice.lang.toLowerCase().startsWith(exact))
      ?? voices.find((voice) => voice.lang.toLowerCase().startsWith(family))
      ?? null;
  }
}
