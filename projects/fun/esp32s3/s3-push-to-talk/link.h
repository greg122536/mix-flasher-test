// Shared by the ESP32-S3 projects: talk on whichever of the board's two USB sockets you use
// (the native "USB" one or the "UART"/"COM" one). Keep the baud rate the sketch asks for.
#pragma once
#include <Arduino.h>

// The socket the last command came from: binary data (audio, captures) goes there.
static Stream *linkPort = &Serial;

// Text goes to both sockets.
class Both : public Print {
 public:
  size_t write(uint8_t c) override { return write(&c, 1); }
  size_t write(const uint8_t *b, size_t n) override {
    Serial.write(b, n);
#if ARDUINO_USB_CDC_ON_BOOT
    Serial0.write(b, n);
#endif
    return n;
  }
};
static Both out;

static void linkBegin(unsigned long baud) {
#if ARDUINO_USB_CDC_ON_BOOT
  Serial0.setTxBufferSize(4096);
  Serial0.begin(baud);
  linkPort = &Serial0;
#endif
  Serial.begin(baud);
}

// One typed line from either socket, or "" if there isn't a whole one yet.
static String linkLine() {
  static String a, b;
  Stream *ports[] = { &Serial,
#if ARDUINO_USB_CDC_ON_BOOT
                      &Serial0
#endif
  };
  String *buffers[] = { &a, &b };
  for (size_t i = 0; i < sizeof ports / sizeof ports[0]; i++) {
    while (ports[i]->available()) {
      char c = ports[i]->read();
      if (c == '\n' || c == '\r') {
        if (buffers[i]->length()) {
          String line = *buffers[i];
          *buffers[i] = "";
          linkPort = ports[i];
          line.trim();
          return line;
        }
      } else if (buffers[i]->length() < 200) {
        *buffers[i] += c;
      }
    }
  }
  return "";
}

// True once for each press of the BOOT button.
static bool bootPressed() {
  static bool was = false;
  static unsigned long changed = 0;
  bool now = digitalRead(0) == LOW;
  if (now != was && millis() - changed > 40) {
    was = now;
    changed = millis();
    return now;
  }
  return false;
}
