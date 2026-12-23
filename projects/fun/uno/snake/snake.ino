// Snake on the 8x8 LED matrix, steered with the joystick.
// Wiring: MAX7219 matrix VCC=5V, GND, DIN=12, CS=10, CLK=11. Joystick VCC=5V, GND, VRx=A0,
// VRy=A1, SW=2. Press the joystick to start again.
#include <LedControl.h>
LedControl lc(12, 11, 10, 1);  // DIN, CLK, CS, number of displays
const byte SW = 2;
byte sx[64], sy[64];
byte len, fx, fy;
int8_t dx, dy;
unsigned long last;
int speedMs;

void food() {
  bool clash;
  do {
    fx = random(8);
    fy = random(8);
    clash = false;
    for (byte i = 0; i < len; i++) clash |= (sx[i] == fx && sy[i] == fy);
  } while (clash);
}

void reset() {
  len = 3;
  for (byte i = 0; i < len; i++) {
    sx[i] = 3 - i;
    sy[i] = 4;
  }
  dx = 1;
  dy = 0;
  speedMs = 350;
  food();
}

void draw() {
  lc.clearDisplay(0);
  for (byte i = 0; i < len; i++) lc.setLed(0, sy[i], sx[i], true);
  if ((millis() / 150) % 2) lc.setLed(0, fy, fx, true);
}

void setup() {
  lc.shutdown(0, false);
  lc.setIntensity(0, 4);
  pinMode(SW, INPUT_PULLUP);
  randomSeed(analogRead(A5));
  reset();
}

void loop() {
  int x = analogRead(A0), y = analogRead(A1);
  if (x < 300 && dx == 0) { dx = -1; dy = 0; }
  else if (x > 700 && dx == 0) { dx = 1; dy = 0; }
  else if (y < 300 && dy == 0) { dx = 0; dy = -1; }
  else if (y > 700 && dy == 0) { dx = 0; dy = 1; }
  if (millis() - last > (unsigned long)speedMs) {
    last = millis();
    int nx = (sx[0] + dx + 8) % 8, ny = (sy[0] + dy + 8) % 8;
    for (byte i = 0; i < len; i++) {
      if (sx[i] == nx && sy[i] == ny) {  // bit yourself
        for (byte k = 0; k < 3; k++) {
          for (byte r = 0; r < 8; r++) lc.setRow(0, r, 0xFF);
          delay(200);
          lc.clearDisplay(0);
          delay(200);
        }
        while (digitalRead(SW) == HIGH) {}
        reset();
        return;
      }
    }
    bool ate = (nx == fx && ny == fy);
    if (ate && len < 64) len++;
    for (int i = len - 1; i > 0; i--) {
      sx[i] = sx[i - 1];
      sy[i] = sy[i - 1];
    }
    sx[0] = nx;
    sy[0] = ny;
    if (ate) {
      food();
      speedMs = max(120, speedMs - 15);
    }
  }
  draw();
}
