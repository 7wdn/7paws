class CatAudio {
  private ctx: AudioContext | null = null;
  private enabled = true;
  private graphReady = false;
  private master: GainNode | null = null;
  private buffer: AudioBuffer | null = null;
  private source: AudioBufferSourceNode | null = null;
  private loading: Promise<void> | null = null;
  private current = 0;

  setEnabled(enabled: boolean): void {
    this.enabled = enabled;
    if (!enabled) this.setPurrIntensity(0);
  }

  private ensureGraph(): boolean {
    if (!this.enabled) return false;
    if (!this.ctx) {
      const AC =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AC) return false;
      this.ctx = new AC();
    }
    if (this.ctx.state === "suspended") {
      void this.ctx.resume().catch(() => {});
    }
    if (this.graphReady) {
      if (!this.buffer && !this.loading) this.loading = this.loadBuffer();
      return true;
    }

    const master = this.ctx.createGain();
    master.gain.value = 0;
    master.connect(this.ctx.destination);
    this.master = master;
    this.graphReady = true;
    this.loading = this.loadBuffer();
    return true;
  }

  private async loadBuffer(): Promise<void> {
    const ctx = this.ctx;
    if (!ctx) return;
    try {
      const response = await fetch("/audio/purring-cat.mp3");
      if (!response.ok) throw new Error("purring audio is unavailable");
      this.buffer = await ctx.decodeAudioData(await response.arrayBuffer());
      if (this.current > 0.01) this.startSource();
    } catch {
      this.buffer = null;
    } finally {
      this.loading = null;
    }
  }

  private startSource(): void {
    if (this.source || !this.ctx || !this.master || !this.buffer) return;
    const source = this.ctx.createBufferSource();
    source.buffer = this.buffer;
    source.loop = true;
    source.connect(this.master);
    source.start();
    this.source = source;
  }

  setPurrIntensity(intensity: number): void {
    const target = this.enabled ? Math.max(0, Math.min(1, intensity)) : 0;
    if (target <= 0.01 && !this.graphReady) return;
    if (Math.abs(target - this.current) < 0.005) return;
    this.current = target;

    if (target > 0.01 && !this.ensureGraph()) return;
    if (!this.ctx || !this.master) return;
    if (target > 0.01 && this.ctx.state === "suspended") {
      void this.ctx.resume().catch(() => {});
    }
    if (target > 0.01) this.startSource();

    const now = this.ctx.currentTime;
    this.master.gain.setTargetAtTime(target * 0.55, now, target > 0.01 ? 0.14 : 0.22);
  }
}

export const catAudio = new CatAudio();

export class CatHandoffAudio {
  private ctx: AudioContext | null = null;
  private buffer: AudioBuffer | null = null;
  private loading: Promise<AudioBuffer | null> | null = null;
  private source: AudioBufferSourceNode | null = null;
  private gain: GainNode | null = null;
  private request = 0;
  private disposed = false;
  private watchdog = 0;
  private finishPlayback: (() => void) | null = null;
  private readonly onVisibilityChange = () => {
    if (document.hidden) this.stop();
  };

  constructor() {
    document.addEventListener("visibilitychange", this.onVisibilityChange);
  }

  preload(): void {
    void this.loadBuffer();
  }

  play(): Promise<void> {
    this.stop();
    if (this.disposed || document.hidden) return Promise.resolve();
    const request = this.request;
    const deadline = performance.now() + 1500;
    return new Promise((resolve) => {
      this.finishPlayback = resolve;
      this.watchdog = window.setTimeout(() => {
        if (request === this.request) this.stop();
      }, 1500);
      void this.start(request, deadline)
        .then((started) => {
          if (!started && request === this.request) this.finish();
        })
        .catch(() => {
          if (request === this.request) this.finish();
        });
    });
  }

  stop(): void {
    this.request += 1;
    this.finish();
    const source = this.source, gain = this.gain, ctx = this.ctx;
    this.source = null;
    this.gain = null;
    if (!source || !gain || !ctx) return;
    try {
      gain.gain.cancelScheduledValues(ctx.currentTime);
      gain.gain.setTargetAtTime(0, ctx.currentTime, 0.015);
      source.stop(ctx.currentTime + 0.06);
    } catch {
      source.disconnect();
      gain.disconnect();
    }
  }

  destroy(): void {
    this.disposed = true;
    this.stop();
    document.removeEventListener("visibilitychange", this.onVisibilityChange);
    if (this.ctx) void this.ctx.close().catch(() => {});
    this.buffer = null;
  }

  private context(): AudioContext | null {
    if (this.disposed) return null;
    if (!this.ctx) {
      const AC = window.AudioContext ||
        (window as unknown as { webkitAudioContext: typeof AudioContext }).webkitAudioContext;
      if (!AC) return null;
      try { this.ctx = new AC(); } catch { return null; }
    }
    return this.ctx;
  }

  private finish(): void {
    window.clearTimeout(this.watchdog);
    this.watchdog = 0;
    const resolve = this.finishPlayback;
    this.finishPlayback = null;
    resolve?.();
  }

  private loadBuffer(): Promise<AudioBuffer | null> {
    const ctx = this.context();
    if (!ctx) return Promise.resolve(null);
    if (this.buffer) return Promise.resolve(this.buffer);
    if (!this.loading) {
      this.loading = fetch("/audio/cat-standoff.mp3")
        .then((response) => {
          if (!response.ok) throw new Error("handoff audio is unavailable");
          return response.arrayBuffer();
        })
        .then((data) => ctx.decodeAudioData(data))
        .then((buffer) => {
          if (this.disposed) return null;
          this.buffer = buffer;
          return buffer;
        })
        .catch(() => null)
        .finally(() => { this.loading = null; });
    }
    return this.loading;
  }

  private async start(request: number, deadline: number): Promise<boolean> {
    const ctx = this.context();
    if (!ctx) return false;
    const [buffer] = await Promise.all([this.loadBuffer(), ctx.resume()]);
    const remaining = (deadline - performance.now()) / 1000;
    if (!buffer || this.disposed || request !== this.request || document.hidden || remaining <= 0.05 || ctx.state !== "running") return false;
    const source = ctx.createBufferSource(), gain = ctx.createGain();
    const now = ctx.currentTime, duration = buffer.duration;
    const fadeIn = Math.min(0.025, duration / 3), fadeOut = Math.min(0.08, duration / 3);
    source.buffer = buffer;
    source.connect(gain);
    gain.connect(ctx.destination);
    gain.gain.setValueAtTime(0, now);
    gain.gain.linearRampToValueAtTime(0.65, now + fadeIn);
    gain.gain.setValueAtTime(0.65, now + duration - fadeOut);
    gain.gain.linearRampToValueAtTime(0, now + duration);
    source.onended = () => {
      source.disconnect();
      gain.disconnect();
      if (this.source === source) { this.source = null; this.gain = null; }
      if (request === this.request) this.finish();
    };
    source.start(now);
    this.source = source;
    this.gain = gain;
    window.clearTimeout(this.watchdog);
    this.watchdog = window.setTimeout(() => {
      if (request === this.request) this.stop();
    }, (duration + 1) * 1000);
    return true;
  }
}
