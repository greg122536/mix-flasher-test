// I2C scanner: lists the address of every chip on the I2C wires and guesses what it is.
// Handy when a sensor or screen doesn't answer. Results in a serial monitor (115200).
// On the Uno, I2C is always A4 (SDA) and A5 (SCL).
#include <Wire.h>
const int SDA_PIN = A4;
const int SCL_PIN = A5;

const char *guess(byte a) {
  switch (a) {
    case 0x3C: case 0x3D: return "OLED screen (SSD1306/SH1106)";
    case 0x27: case 0x3F: return "LCD backpack (PCF8574)";
    case 0x68: return "clock (DS3231) or motion sensor (MPU6050)";
    case 0x76: case 0x77: return "air sensor (BME280/BMP280)";
    case 0x23: return "light sensor (BH1750)";
    case 0x48: return "ADC (ADS1115) or temperature (TMP102)";
    case 0x50: case 0x57: return "memory (EEPROM)";
    case 0x29: return "distance sensor (VL53L0X)";
    default: return "";
  }
}

void setup() {
  Serial.begin(115200);
  Wire.begin();
  Serial.print("I2C scanner on SDA pin ");
  Serial.print(SDA_PIN);
  Serial.print(" and SCL pin ");
  Serial.println(SCL_PIN);
}

void loop() {
  int n = 0;
  Serial.println();
  Serial.println("Scanning...");
  for (byte a = 1; a < 127; a++) {
    Wire.beginTransmission(a);
    if (Wire.endTransmission() == 0) {
      Serial.print("  0x");
      if (a < 16) Serial.print('0');
      Serial.print(a, HEX);
      Serial.print("  ");
      Serial.println(guess(a));
      n++;
    }
  }
  if (!n) Serial.println("  Nothing answered. Check the wires, power, and that SDA and SCL aren't swapped.");
  delay(3000);
}
