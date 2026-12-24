// Gesture trainer: a small neural network that learns 3 movements you show it, trained on the
// board itself. Hold the sensor, show each movement 5 times, then it names what you do.
//
// Parts: MPU6050 (GY-521) motion sensor.
// Wiring: VCC -> 3V3, GND -> GND, SDA -> GPIO 8, SCL -> GPIO 9
// Type in a serial monitor (115200):
//   teach 1        (or 2, 3) then press BOOT and do the movement; 5 times each
//   train          then just press BOOT and move: it says which one it was
//   forget
#include <Wire.h>
#include <Preferences.h>
#include <math.h>
#include "board_light.h"
#include "link.h"

const int SENSOR = 0x68;
const int STEPS = 32;                 // 32 readings over about 1.3 s
const int INPUTS = STEPS * 3, HIDDEN = 16, KINDS = 3, EXAMPLES = 5;

struct Net { float a[HIDDEN][INPUTS + 1]; float b[KINDS][HIDDEN + 1]; };
Net net;
float shown[KINDS][EXAMPLES][INPUTS];
int count[KINDS] = { 0, 0, 0 };
int teaching = -1;
bool trained = false;
Preferences prefs;

bool write8(uint8_t reg, uint8_t value) {
  Wire.beginTransmission(SENSOR);
  Wire.write(reg);
  Wire.write(value);
  return Wire.endTransmission() == 0;
}

bool record(float *x) {
  light(0, 0, 80);
  float first[3] = { 0, 0, 0 };
  for (int s = 0; s < STEPS; s++) {
    Wire.beginTransmission(SENSOR);
    Wire.write(0x3B);
    if (Wire.endTransmission(false) != 0 || Wire.requestFrom(SENSOR, 6) != 6) {
      out.println("The sensor didn't answer. Check the wiring.");
      light(80, 0, 0);
      return false;
    }
    for (int k = 0; k < 3; k++) {
      int hi = Wire.read();
      int16_t raw = (hi << 8) | Wire.read();
      float g = raw / 16384.0f;
      if (s == 0) first[k] = g;
      x[s * 3 + k] = g - first[k];
    }
    delay(40);
  }
  light(0, 30, 0);
  return true;
}

// One pass through the network. h and y are filled in; y adds up to 1.
void run(const float *x, float *h, float *y) {
  for (int i = 0; i < HIDDEN; i++) {
    float s = net.a[i][INPUTS];
    for (int j = 0; j < INPUTS; j++) s += net.a[i][j] * x[j];
    h[i] = tanhf(s);
  }
  float total = 0;
  for (int k = 0; k < KINDS; k++) {
    float s = net.b[k][HIDDEN];
    for (int i = 0; i < HIDDEN; i++) s += net.b[k][i] * h[i];
    y[k] = expf(constrain(s, -30.0f, 30.0f));
    total += y[k];
  }
  for (int k = 0; k < KINDS; k++) y[k] /= total;
}

float randomWeight() { return (esp_random() % 2001 - 1000) / 10000.0f; }

void train() {
  for (int k = 0; k < KINDS; k++)
    if (count[k] < 2) { out.printf("Show movement %d at least twice first.\n", k + 1); return; }
  for (int i = 0; i < HIDDEN; i++) for (int j = 0; j <= INPUTS; j++) net.a[i][j] = randomWeight();
  for (int k = 0; k < KINDS; k++) for (int i = 0; i <= HIDDEN; i++) net.b[k][i] = randomWeight();
  out.println("Training...");
  const float rate = 0.03;
  float loss = 0;
  for (int round = 0; round < 300; round++) {
    loss = 0;
    int seen = 0;
    for (int e = 0; e < EXAMPLES; e++)
      for (int k = 0; k < KINDS; k++) {
        if (e >= count[k]) continue;
        const float *x = shown[k][e];
        float h[HIDDEN], y[KINDS];
        run(x, h, y);
        loss -= logf(y[k] + 1e-6f);
        seen++;
        float back[HIDDEN] = { 0 };
        for (int o = 0; o < KINDS; o++) {
          float err = y[o] - (o == k ? 1 : 0);
          for (int i = 0; i < HIDDEN; i++) {
            back[i] += err * net.b[o][i];
            net.b[o][i] -= rate * err * h[i];
          }
          net.b[o][HIDDEN] -= rate * err;
        }
        for (int i = 0; i < HIDDEN; i++) {
          float d = back[i] * (1 - h[i] * h[i]) * rate;
          for (int j = 0; j < INPUTS; j++) net.a[i][j] -= d * x[j];
          net.a[i][INPUTS] -= d;
        }
      }
    loss /= seen;
    if (round % 50 == 0) out.printf("round %d, error %.3f\n", round, loss);
    delay(1);
  }
  trained = true;
  if (prefs.putBytes("net", &net, sizeof net) != sizeof net) out.println("Couldn't save: it works until you unplug.");
  out.printf("Done (error %.3f). Press BOOT and move.\n", loss);
}

void setup() {
  linkBegin(115200);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  Wire.begin(8, 9);
  delay(100);
  if (!write8(0x6B, 0)) out.println("No MPU6050 found. Check the wiring.");
  write8(0x1C, 0);  // +-2 g
  prefs.begin("gesture");
  if (prefs.getBytesLength("net") == sizeof net) {
    prefs.getBytes("net", &net, sizeof net);
    trained = true;
  }
  out.println(trained ? "Trained already. Press BOOT and move, or teach 1 to start again." : "Type teach 1, then press BOOT and move.");
  light(0, 30, 0);
}

void loop() {
  String line = linkLine();
  if (line.startsWith("teach ")) {
    int k = line.substring(6).toInt() - 1;
    if (k >= 0 && k < KINDS) {
      teaching = k;
      count[k] = 0;
      out.printf("Press BOOT and do movement %d (%d times).\n", k + 1, EXAMPLES);
    }
  } else if (line == "train") {
    teaching = -1;
    train();
  } else if (line == "forget") {
    prefs.clear();
    trained = false;
    memset(count, 0, sizeof count);
    out.println("Forgotten.");
  }
  if (!bootPressed()) return;
  static float x[INPUTS];
  delay(200);  // let the press settle before moving
  if (!record(x)) return;
  if (teaching >= 0) {
    memcpy(shown[teaching][count[teaching]++], x, sizeof x);
    out.printf("Movement %d: %d of %d.\n", teaching + 1, count[teaching], EXAMPLES);
    if (count[teaching] == EXAMPLES) {
      out.println("That's enough. Teach the next one, or type train.");
      teaching = -1;
    }
  } else if (trained) {
    float h[HIDDEN], y[KINDS];
    run(x, h, y);
    int best = 0;
    for (int k = 1; k < KINDS; k++) if (y[k] > y[best]) best = k;
    out.printf("Movement %d (%.0f%% sure).\n", best + 1, y[best] * 100);
    light(best == 0 ? 255 : 0, best == 1 ? 255 : 0, best == 2 ? 255 : 0);
  }
}
