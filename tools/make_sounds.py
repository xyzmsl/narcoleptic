import subprocess
import wave
from pathlib import Path

import numpy as np

RATE = 48_000
OUT = Path(__file__).parent.parent / "assets" / "sounds"
noise = np.random.default_rng(7)

def seconds(length):
    return np.arange(int(length * RATE)) / RATE

def filtered_noise(length, low, high):
    count = int(length * RATE)
    spectrum = np.fft.rfft(noise.standard_normal(count))
    hertz = np.fft.rfftfreq(count, 1 / RATE)
    spectrum *= 1 / (1 + (hertz / high) ** 4) * (1 - 1 / (1 + (hertz / low) ** 4))
    sound = np.fft.irfft(spectrum, count)
    return sound / np.abs(sound).max()

def save(name, sound, peak):
    sound = sound / np.abs(sound).max() * peak
    path = OUT / f"{name}.wav"
    with wave.open(str(path), "wb") as file:
        file.setnchannels(1 if sound.ndim == 1 else sound.shape[1])
        file.setsampwidth(2)
        file.setframerate(RATE)
        file.writeframes((sound * 32767).astype("<i2").tobytes())
    return path

def save_ogg(name, sound, peak):
    path = save(name, sound, peak)
    command = ["ffmpeg", "-loglevel", "error", "-y", "-i", path, "-c:a", "libvorbis"]
    subprocess.run([*command, "-q:a", "5", path.with_suffix(".ogg")], check=True)
    path.unlink()

def short_sounds():
    t = seconds(0.16)
    scrape = filtered_noise(0.16, 300, 2500) * np.exp(-t * 45)
    heel = np.sin(2 * np.pi * 85 * t) * np.exp(-t * 40)
    save("step", (0.6 * scrape + heel) * np.minimum(t * 800, 1), 0.7)

    t = seconds(0.25)
    save("jump", filtered_noise(0.25, 400, 1800) * np.sin(np.pi * t / 0.25) ** 2, 0.5)

    t = seconds(0.35)
    thump = np.sin(2 * np.pi * (60 * t + 2.5 * (1 - np.exp(-t * 30)))) * np.exp(-t * 14)
    save("land", thump + 0.35 * filtered_noise(0.35, 100, 1200) * np.exp(-t * 35), 0.9)

    t = seconds(0.4)
    knock = sum(
        loud * np.sin(2 * np.pi * hertz * t) * np.exp(-t * fade)
        for hertz, loud, fade in [(128, 1, 16), (211, 0.7, 22), (342, 0.5, 30), (613, 0.3, 45)]
    )
    save("impact", knock + 0.5 * filtered_noise(0.4, 200, 3000) * np.exp(-t * 90), 0.9)

def loops():
    t = seconds(2)
    hum = sum(np.sin(2 * np.pi * 100 * k * t + k) / k**1.3 for k in (1, 2, 3, 4, 6))
    save_ogg("hum", hum * (1 + 0.1 * np.sin(2 * np.pi * 1.5 * t)), 0.4)

    t = seconds(4)
    chime = np.zeros_like(t)
    for start, hertz in [(0, 880), (1, 1174.5), (2, 1318.5), (3, 1174.5)]:
        since = (t - start) % 4
        chime += np.sin(2 * np.pi * hertz * since) * np.exp(-since * 2.2) * np.minimum(since * 400, 1)
        chime += 0.3 * np.sin(4.02 * np.pi * hertz * since) * np.exp(-since * 5)
    save_ogg("chime", chime, 0.5)

def music():
    beat = 0.5
    length = 64 * beat
    t = seconds(length)
    left, right = np.zeros_like(t), np.zeros_like(t)
    note = lambda n: 440 * 2 ** ((n - 69) / 12)

    chords = [(45, 52, 60, 64), (41, 48, 57, 64), (48, 55, 60, 67), (43, 50, 59, 62)] * 2
    bar = length / len(chords)
    for i, chord in enumerate(chords):
        since = (t - i * bar) % length
        swell = np.interp(since, [0, 1.5, bar, bar + 2], [0, 1, 0.8, 0])
        for k, n in enumerate(chord):
            for detune, side in ((0.997, left), (1.003, right)):
                wave_ = np.sin(2 * np.pi * note(n) * detune * since)
                wave_ += 0.25 * np.sin(4 * np.pi * note(n) * detune * since + k)
                side += 0.16 * wave_ * swell

    for step in range(64):
        if noise.random() < 0.45:
            continue
        chord = chords[int(step * beat / bar)]
        n = chord[noise.integers(1, 4)] + 12 * noise.integers(1, 3)
        since = (t - step * beat) % length
        pluck = np.sin(2 * np.pi * note(n) * since) * np.exp(-since * 3) * np.minimum(since * 300, 1)
        place = noise.random()
        left += 0.12 * pluck * (1 - place)
        right += 0.12 * pluck * place
    save_ogg("music", np.stack([left, right], axis=1), 0.6)

def props():
    t = seconds(0.9)
    latch = filtered_noise(0.9, 800, 5000) * np.exp(-t * 90)
    pitch = 170 + 60 * np.sin(2 * np.pi * 1.3 * t) + 25 * np.sin(2 * np.pi * 7 * t)
    phase = 2 * np.pi * np.cumsum(pitch) / RATE
    creak = sum(np.sin(k * phase) / k for k in range(1, 12)) * np.sin(np.pi * t / 0.9) ** 2
    save("door", latch + 0.25 * creak + 0.1 * filtered_noise(0.9, 200, 1500) * np.exp(-t * 4), 0.6)

    t = seconds(0.5)
    first = np.sin(2 * np.pi * 1318.5 * t) * np.exp(-t * 14)
    since = np.maximum(t - 0.07, 0)
    second = np.sin(2 * np.pi * 1975.5 * since) * np.exp(-since * 9) * np.minimum(since * 800, 1)
    save("coin", first * np.minimum(t * 800, 1) + second, 0.6)

OUT.mkdir(parents=True, exist_ok=True)
short_sounds()
loops()
music()
props()
