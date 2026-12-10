const SOUND_KEY = "pm.notify.sound";
const TONE_HZ = 880;
const TONE_SECONDS = 0.13;
const TONE_GAIN = 0.06;

export function notifications(browser) {
  let target = "";
  const shown = new Map();
  let audio;
  let sound = false;
  try { sound = browser.localStorage.getItem(SOUND_KEY) === "1"; } catch {}

  function unlockSound() {
    if (!sound) return;
    const Audio = browser.AudioContext ?? browser.webkitAudioContext;
    if (!Audio) return;
    try {
      audio ??= new Audio();
      if (audio.state === "suspended") void audio.resume().catch(() => {});
    } catch {}
  }

  function chime() {
    if (!sound || audio?.state !== "running") return;
    const oscillator = audio.createOscillator();
    const gain = audio.createGain();
    oscillator.frequency.value = TONE_HZ;
    gain.gain.value = TONE_GAIN;
    oscillator.connect(gain);
    gain.connect(audio.destination);
    oscillator.onended = () => {
      oscillator.disconnect();
      gain.disconnect();
    };
    oscillator.start();
    oscillator.stop(audio.currentTime + TONE_SECONDS);
  }

  function permission() {
    return browser.isSecureContext && browser.Notification
      ? browser.Notification.permission
      : "unsupported";
  }

  function close(key) {
    const notice = shown.get(key);
    if (!notice) return;
    notice.onclick = null;
    notice.close();
    shown.delete(key);
  }

  return {
    permission,
    chime,
    unlockSound,
    soundEnabled: () => sound,
    setSound(enabled) {
      sound = enabled;
      try { browser.localStorage.setItem(SOUND_KEY, enabled ? "1" : "0"); } catch {}
      unlockSound();
    },
    request() {
      return permission() === "default"
        ? browser.Notification.requestPermission()
        : Promise.resolve(permission());
    },
    show(key, title, body, destination) {
      if (permission() !== "granted") return false;
      try {
        const notice = new browser.Notification(title, { body });
        close(key);
        shown.set(key, notice);
        notice.onclick = () => {
          target = destination;
          browser.focus();
          notice.close();
        };
        notice.onclose = () => {
          if (shown.get(key) === notice) shown.delete(key);
        };
        return true;
      } catch {
        return false;
      }
    },
    takeTarget() {
      const selected = target;
      target = "";
      return selected;
    },
    close,
    clear() {
      target = "";
      for (const key of shown.keys()) close(key);
      shown.clear();
    },
  };
}
