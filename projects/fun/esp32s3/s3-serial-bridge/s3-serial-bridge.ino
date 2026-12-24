// Serial bridge: a USB-to-serial adapter for your own devices (another board, a router's console,
// a GPS module). What you type goes out of GPIO 17; what comes in on GPIO 18 shows up here.
//
// Parts: jumper wires to the other device's serial pins (3.3 V only, not RS-232 or 5 V).
// Wiring: GPIO 17 (TX) -> their RX,  GPIO 18 (RX) -> their TX,  GND -> GND
// Press BOOT to change the speed of the wired side (115200, 9600, 57600, 38400).
// Your computer's side: a serial monitor at 115200.
#include "board_light.h"
#include "link.h"

const uint32_t SPEEDS[] = { 115200, 9600, 57600, 38400 };
int speed = 0;

void setup() {
  linkBegin(115200);
  lightBegin();
  pinMode(0, INPUT_PULLUP);
  Serial1.setRxBufferSize(4096);
  Serial1.begin(SPEEDS[speed], SERIAL_8N1, 18, 17);
  light(0, 30, 0);
}

void loop() {
  uint8_t buf[128];
  size_t n = 0;
  while (n < sizeof buf && Serial1.available()) buf[n++] = Serial1.read();
  if (n) out.write(buf, n);
  while (Serial.available()) Serial1.write(Serial.read());
#if ARDUINO_USB_CDC_ON_BOOT
  while (Serial0.available()) Serial1.write(Serial0.read());
#endif
  if (bootPressed()) {
    speed = (speed + 1) % 4;
    Serial1.updateBaudRate(SPEEDS[speed]);
    out.printf("\n[wired side now %lu baud]\n", (unsigned long)SPEEDS[speed]);
  }
}
