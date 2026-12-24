// Wall wire finder: senses the 50/60 Hz electric field around live mains cables, without
// touching anything. A hint only: never drill or cut because of it, and switch the circuit off
// at the breaker before any work.
//
// Wiring: a 10 cm piece of wire in the pin named SENSE_PIN below, and a 10 megohm resistor from that pin
// to GND. Nothing else. Hold the board by the USB cable end and slide the wire along the wall.
//
// Sends 10 lines a second over USB at 115200 baud: "MF1 <50 Hz level> <60 Hz level> <peak to peak>"
// for Mix Flasher's wall scan. The board's light turns red when the field is strong.

#include "board_light.h"

#if defined(CONFIG_IDF_TARGET_ESP32)
const int SENSE_PIN = 34;  // input-only pin, ADC1
#else
const int SENSE_PIN = 1;   // ADC1 channel on the S3, C3, C6 and C5 DevKits
#endif
const int N = 200;  // 200 samples at 2000 a second = 0.1 s: 50 Hz and 60 Hz fall exactly on bins 5 and 6
const unsigned long STEP_US = 500;
int samples[N];

float level(int bin, float mean) {
  float w = 2.0 * PI * bin / N, coeff = 2.0 * cos(w), s1 = 0, s2 = 0;
  for (int i = 0; i < N; i++) {
    float s = (samples[i] - mean) + coeff * s1 - s2;
    s2 = s1;
    s1 = s;
  }
  // Scaled to the Uno's 10-bit counts so both boards read alike.
  return sqrt(s1 * s1 + s2 * s2 - coeff * s1 * s2) / (N / 2) / 4.0;
}

void setup() {
  Serial.begin(115200);
  lightBegin();
  analogReadResolution(12);
}

void loop() {
  unsigned long next = micros();
  long sum = 0;
  int lo = 4095, hi = 0;
  for (int i = 0; i < N; i++) {
    while ((long)(micros() - next) < 0) {}
    next += STEP_US;
    samples[i] = analogRead(SENSE_PIN);
    sum += samples[i];
    lo = min(lo, samples[i]);
    hi = max(hi, samples[i]);
  }
  float mean = (float)sum / N;
  float l50 = level(5, mean), l60 = level(6, mean);
  if (max(l50, l60) > 40) light(255, 0, 0); else light(0, 0, 0);
  Serial.printf("MF1 %.1f %.1f %d\n", l50, l60, (hi - lo) / 4);
}
