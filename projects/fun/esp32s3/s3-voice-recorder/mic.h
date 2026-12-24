// The INMP441 I2S microphone, 16 kHz, 16-bit, one channel.
// Wiring (3.3 V only):  VDD -> 3V3,  GND -> GND,  L/R -> GND,
//                       SCK -> GPIO 4,  WS -> GPIO 5,  SD -> GPIO 6
#pragma once
#include <ESP_I2S.h>

static const int MIC_SCK = 4, MIC_WS = 5, MIC_SD = 6;
static const uint32_t MIC_RATE = 16000;
static I2SClass mic;

static bool micBegin() {
  mic.setPins(MIC_SCK, MIC_WS, -1, MIC_SD);
  return mic.begin(I2S_MODE_STD, MIC_RATE, I2S_DATA_BIT_WIDTH_32BIT, I2S_SLOT_MODE_MONO, I2S_STD_SLOT_LEFT);
}

// Reads up to n samples (256 at most). The microphone sends 24 bits in a 32-bit slot; keeping
// bits 14 and up makes normal speech loud enough.
static size_t micRead(int16_t *to, size_t n) {
  static int32_t raw[256];
  if (n > 256) n = 256;
  size_t got = mic.readBytes((char *)raw, n * 4) / 4;
  for (size_t i = 0; i < got; i++) to[i] = (int16_t)constrain(raw[i] >> 14, -32768L, 32767L);
  return got;
}
