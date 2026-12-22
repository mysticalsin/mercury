// Runs on the audio thread. Hands over a quarter second of mono 16-bit sound at a time.
class Capture extends AudioWorkletProcessor {
  constructor() {
    super();
    this.block = new Int16Array(Math.round(sampleRate / 4));
    this.filled = 0;
    this.muted = false;
    this.port.onmessage = ({ data }) => {
      this.send();
      this.muted = data.muted;
      this.port.postMessage({ settled: true });
    };
  }

  send() {
    if (this.muted || !this.filled) return;
    const pcm = this.block.slice(0, this.filled).buffer;
    this.filled = 0;
    this.port.postMessage({ pcm }, [pcm]);
  }

  process([channels]) {
    if (this.muted || !channels.length) return true;
    for (let i = 0; i < channels[0].length; i++) {
      let sum = 0;
      for (const channel of channels) sum += channel[i];
      this.block[this.filled++] = Math.max(-1, Math.min(1, sum / channels.length)) * 32767;
      if (this.filled === this.block.length) this.send();
    }
    return true;
  }
}

registerProcessor("mercury-capture", Capture);
