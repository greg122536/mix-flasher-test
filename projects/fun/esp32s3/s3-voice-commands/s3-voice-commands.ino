// Voice commands on the board itself: teach it up to 5 words of your own, then say one and the
// light changes colour. No computer or internet needed once taught. It compares the shape of
// your sound with what you taught it, so it knows your words in your voice; it doesn't
// understand speech in general.
//
// Parts: INMP441 microphone.
// Wiring: VDD -> 3V3, GND -> GND, L/R -> GND, SCK -> GPIO 4, WS -> GPIO 5, SD -> GPIO 6
// Type in a serial monitor (115200):
//   teach 1 lamp     then say the word 3 times, with a short pause between
//   list             forget            strict 1.3 (lower is pickier; 1.6 to start)
// Stay quiet for the first second after it starts: it listens to the room's background noise.
#include <Preferences.h>
#include <math.h>
#include "board_light.h"
#include "mic.h"
#include "link.h"

const int FRAME = 512;    // 32 ms
const int BANDS = 12;
const int MAX_LEN = 48;   // about 1.5 s
const int WORDS = 5, TAKES = 3;

struct Take { uint8_t len; int8_t f[MAX_LEN][BANDS]; };
struct Word { char name[16]; Take takes[TAKES]; };

Preferences prefs;
Word words[WORDS];
float quiet = 100;
float strict = 1.6;
int teaching = -1, takesDone = 0;

// Small radix-2 FFT, enough for one frame.
void fft(float *re, float *im, int n) {
  for (int i = 1, j = 0; i < n; i++) {
    int bit = n >> 1;
    for (; j & bit; bit >>= 1) j ^= bit;
    j ^= bit;
    if (i < j) { float t = re[i]; re[i] = re[j]; re[j] = t; t = im[i]; im[i] = im[j]; im[j] = t; }
  }
  for (int len = 2; len <= n; len <<= 1) {
    float ang = -2 * PI / len, wr = cosf(ang), wi = sinf(ang);
    for (int i = 0; i < n; i += len) {
      float cr = 1, ci = 0;
      for (int k = 0; k < len / 2; k++) {
        int a = i + k, b = a + len / 2;
        float tr = re[b] * cr - im[b] * ci, ti = re[b] * ci + im[b] * cr;
        re[b] = re[a] - tr; im[b] = im[a] - ti;
        re[a] += tr; im[a] += ti;
        float next = cr * wr - ci * wi;
        ci = cr * wi + ci * wr;
        cr = next;
      }
    }
  }
}

// Reads one frame and returns how loud it is.
float readFrame(int16_t *s) {
  int got = 0;
  while (got < FRAME) {
    size_t n = micRead(s + got, FRAME - got);
    if (!n) return 0;  // the microphone isn't sending anything
    got += n;
  }
  float mean = 0, sum = 0;
  for (int i = 0; i < FRAME; i++) mean += s[i];
  mean /= FRAME;
  for (int i = 0; i < FRAME; i++) sum += (s[i] - mean) * (s[i] - mean);
  return sqrtf(sum / FRAME);
}

// The frame's energy in 12 bands from 150 Hz to 4 kHz, minus their average, so that how loud
// you speak doesn't matter.
void features(const int16_t *s, int8_t *f) {
  static float re[FRAME], im[FRAME];
  for (int i = 0; i < FRAME; i++) {
    re[i] = s[i] * (0.54f - 0.46f * cosf(2 * PI * i / (FRAME - 1)));
    im[i] = 0;
  }
  fft(re, im, FRAME);
  const float edges[BANDS + 1] = { 150, 250, 350, 470, 610, 780, 990, 1250, 1580, 2000, 2500, 3150, 4000 };
  float e[BANDS], mean = 0;
  for (int b = 0; b < BANDS; b++) {
    float sum = 1;
    for (int k = edges[b] * FRAME / MIC_RATE; k < edges[b + 1] * FRAME / MIC_RATE; k++) sum += re[k] * re[k] + im[k] * im[k];
    e[b] = log2f(sum);
    mean += e[b] / BANDS;
  }
  for (int b = 0; b < BANDS; b++) f[b] = constrain((int)((e[b] - mean) * 16), -127, 127);
}

// Waits for a word: starts when the sound rises well above the room, ends after a short silence.
// Returns false if nothing was said.
bool hear(Take &t) {
  static int16_t s[FRAME];
  float level = readFrame(s);
  if (level < quiet * 3 + 100) {
    quiet = quiet * 0.95f + level * 0.05f;
    return false;
  }
  t.len = 0;
  int silent = 0;
  while (t.len < MAX_LEN && silent < 8) {
    features(s, t.f[t.len++]);
    level = readFrame(s);
    silent = level < quiet * 2 + 60 ? silent + 1 : 0;
  }
  t.len -= min(silent, (int)t.len);
  return t.len >= 6;
}

// Dynamic time warping: how different two words are, allowing for speaking faster or slower.
float distance(const Take &a, const Take &b) {
  if (!a.len || !b.len) return 1e9;
  float row[MAX_LEN + 1];
  for (int j = 0; j <= b.len; j++) row[j] = 1e9;
  row[0] = 0;
  for (int i = 1; i <= a.len; i++) {
    float diagonal = row[0];
    row[0] = 1e9;
    for (int j = 1; j <= b.len; j++) {
      float d = 0;
      for (int k = 0; k < BANDS; k++) d += abs(a.f[i - 1][k] - b.f[j - 1][k]);
      d /= BANDS * 16.0f;
      float best = min(diagonal, min(row[j], row[j - 1]));
      diagonal = row[j];
      row[j] = best + d;
    }
  }
  return row[b.len] / max(a.len, b.len);
}

void save(int n) {
  char key[4];
  snprintf(key, sizeof key, "w%d", n);
  if (prefs.putBytes(key, &words[n], sizeof(Word)) != sizeof(Word)) out.println("Couldn't save it: it works until you unplug.");
}

void command(const String &line) {
  if (line.startsWith("teach ") && line.length() >= 7) {
    int n = line.substring(6).toInt() - 1;
    if (n < 0 || n >= WORDS) { out.println("Use teach 1 to teach 5."); return; }
    String name = line.substring(7);
    name.trim();
    if (!name.length()) name = "word " + String(n + 1);
    memset(&words[n], 0, sizeof(Word));
    strlcpy(words[n].name, name.c_str(), sizeof words[n].name);
    teaching = n;
    takesDone = 0;
    out.printf("Say \"%s\" now (1 of %d).\n", words[n].name, TAKES);
    light(80, 40, 0);
  } else if (line == "list") {
    for (int i = 0; i < WORDS; i++) out.printf("%d: %s\n", i + 1, words[i].takes[0].len ? words[i].name : "-");
  } else if (line == "forget") {
    prefs.clear();
    memset(words, 0, sizeof words);
    out.println("All words forgotten.");
  } else if (line.startsWith("strict ")) {
    strict = constrain(line.substring(7).toFloat(), 0.3f, 5.0f);
    prefs.putFloat("strict", strict);
    out.printf("Strictness %.2f.\n", strict);
  }
}

void setup() {
  linkBegin(115200);
  lightBegin();
  if (!micBegin()) out.println("The microphone didn't start. Check the wiring.");
  prefs.begin("voice");
  for (int i = 0; i < WORDS; i++) {
    char key[4];
    snprintf(key, sizeof key, "w%d", i);
    if (prefs.getBytesLength(key) == sizeof(Word)) prefs.getBytes(key, &words[i], sizeof(Word));
  }
  strict = prefs.getFloat("strict", 1.6);
  static int16_t s[FRAME];
  quiet = 0;
  for (int i = 0; i < 30; i++) quiet += readFrame(s) / 30;
  out.println("Ready. Type: teach 1 lamp   (then list, forget, strict 1.3)");
}

void loop() {
  String line = linkLine();
  if (line.length()) command(line);
  static Take heard;
  if (!hear(heard)) return;
  if (teaching >= 0) {
    words[teaching].takes[takesDone++] = heard;
    if (takesDone < TAKES) {
      out.printf("Got it. Again (%d of %d).\n", takesDone + 1, TAKES);
    } else {
      save(teaching);
      out.printf("Learned \"%s\".\n", words[teaching].name);
      teaching = -1;
      light(0, 30, 0);
    }
    delay(400);
    return;
  }
  int best = -1;
  float score = 1e9;
  for (int i = 0; i < WORDS; i++)
    for (int t = 0; t < TAKES; t++) {
      float d = distance(heard, words[i].takes[t]);
      if (d < score) { score = d; best = i; }
    }
  if (best >= 0 && score <= strict) {
    const uint8_t colours[WORDS][3] = { { 255, 0, 0 }, { 0, 255, 0 }, { 0, 0, 255 }, { 255, 160, 0 }, { 0, 0, 0 } };
    out.printf("Heard \"%s\" (difference %.2f).\n", words[best].name, score);
    light(colours[best][0], colours[best][1], colours[best][2]);
  } else if (best >= 0) {
    out.printf("Not one of your words (closest %.2f, limit %.2f).\n", score, strict);
  }
}
