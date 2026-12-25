// I2C scanner: lists the address of every chip on the I2C wires and guesses what it is.
// Handy when a sensor or screen doesn't answer. Results in a serial monitor (115200).
#include <Wire.h>
const int SDA_PIN = 4;
const int SCL_PIN = 5;

const char *guess(uint8_t a) {
  switch (a) {
    case 0x3C: case 0x3D: return "OLED screen (SSD1306/SH1106)";
    case 0x27: case 0x3F: return "LCD backpack (PCF8574)";
    case 0x68: return "clock (DS3231) or motion sensor (MPU6050)";
    case 0x76: case 0x77: return "air sensor (BME280/BMP280)";
    case 0x23: return "light sensor (BH1750)";
    case 0x40: return "temperature/humidity (HTU21D/SHT) or PWM driver (PCA9685)";
    case 0x48: return "ADC (ADS1115) or temperature (TMP102)";
    case 0x50: case 0x57: return "memory (EEPROM)";
    case 0x29: return "distance sensor (VL53L0X)";
    default: return "";
  }
}

void setup() {
  Serial.begin(115200);
  Wire.setSDA(SDA_PIN);
  Wire.setSCL(SCL_PIN);
  Wire.begin();
}

void loop() {
  int n = 0;
  Serial.printf("\nScanning I2C on GP%d (SDA) and GP%d (SCL)...\n", SDA_PIN, SCL_PIN);
  for (uint8_t a = 1; a < 127; a++) {
    Wire.beginTransmission(a);
    if (Wire.endTransmission() == 0) {
      Serial.printf("  0x%02X  %s\n", a, guess(a));
      n++;
    }
  }
  if (!n) Serial.println("  Nothing answered. Check the wires, power, and that SDA and SCL aren't swapped.");
  delay(3000);
}
