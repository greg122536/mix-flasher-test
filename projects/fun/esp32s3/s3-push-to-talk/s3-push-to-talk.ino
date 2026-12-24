// Push to talk to this computer: hold BOOT, speak, let go. The sound goes over the USB cable to
// listen.py on this computer, which saves it and writes down what you said with whisper.cpp or
// OpenAI Whisper, both of which run on this computer. No Wi-Fi is used.
//
// Parts: INMP441 microphone.
// Wiring: VDD -> 3V3, GND -> GND, L/R -> GND, SCK -> GPIO 4, WS -> GPIO 5, SD -> GPIO 6
// On this computer:  python3 listen.py     (921600 baud; it finds the board)
#include "board_light.h"
#include "mic.h"
#include "audiolink.h"

bool talking = false;

void setup() {
  linkBegin(921600);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  if (!micBegin()) out.println("The microphone didn't start. Check the wiring.");
  delay(500);
  out.println("Hold BOOT and speak. Run listen.py on this computer to hear you.");
  light(0, 30, 0);
}

void loop() {
  linkLine();  // listen.py says hello, so the sound goes to the socket it's on
  bool held = digitalRead(0) == LOW;
  if (held && !talking) light(80, 0, 0);
  int16_t block[256];
  size_t n = micRead(block, 256);
  if (held) {
    talking = true;
    if (n) sendAudio(block, n);
  } else if (talking) {
    talking = false;
    sendAudio(nullptr, 0);
    light(0, 30, 0);
  }
}
