// I2C scanner: lists the address of every chip wired to the I2C pins, every 3 seconds, with a
// guess at what it might be.
//
// Parts: the I2C module you want to find (3.3 V).
// Wiring: VCC -> 3V3, GND -> GND, SDA -> GPIO 8, SCL -> GPIO 9
// Results: a serial monitor, 115200.
#include <Wire.h>
#include "board_light.h"
#include "link.h"

const char *guess(int a) {
  switch (a) {
    case 0x23: return "BH1750 light sensor";
    case 0x27: case 0x3F: return "LCD backpack";
    case 0x3C: case 0x3D: return "OLED display";
    case 0x40: return "PCA9685 servo board or INA219";
    case 0x48: return "ADS1115 or temperature sensor";
    case 0x50: return "EEPROM memory";
    case 0x68: return "MPU6050 motion sensor or DS3231 clock";
    case 0x76: case 0x77: return "BMP280 / BME280 weather sensor";
    default: return "";
  }
}

void setup() {
  linkBegin(115200);
  lightBegin();
  Wire.begin(8, 9);
}

void loop() {
  linkLine();
  int found = 0;
  for (int a = 1; a < 127; a++) {
    Wire.beginTransmission(a);
    if (Wire.endTransmission() == 0) {
      out.printf("Found 0x%02X %s\n", a, guess(a));
      found++;
    }
  }
  out.printf("%d device(s).\n\n", found);
  light(0, found ? 60 : 0, found ? 0 : 30);
  delay(3000);
}
