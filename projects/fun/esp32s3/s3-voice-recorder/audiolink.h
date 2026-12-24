// Sends sound to listen.py on this computer, over the USB cable: "MFAU", a 2-byte length, then
// 16-bit samples. A length of 0 ends the recording.
#pragma once
#include "link.h"

static void sendAudio(const int16_t *samples, size_t count) {
  uint16_t bytes = count * 2;
  uint8_t head[6] = { 'M', 'F', 'A', 'U', (uint8_t)(bytes & 0xFF), (uint8_t)(bytes >> 8) };
  linkPort->write(head, sizeof head);
  if (bytes) linkPort->write((const uint8_t *)samples, bytes);
}
