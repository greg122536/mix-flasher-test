// Card lock light: the first card or tag you scan becomes the key. Scan it again for green;
// any other card gives red. Type "forget" in the serial monitor (9600) to choose a new key.
// Wiring (the RC522 runs on 3.3 V ONLY - never 5 V): 3.3V, GND, RST=9, SDA(SS)=10, MOSI=11,
// MISO=12, SCK=13. Green LED on pin 5, red LED on pin 4, each through 220 ohm to GND.
#include <SPI.h>
#include <MFRC522.h>
#include <EEPROM.h>
MFRC522 rfid(10, 9);
const byte GREEN = 5, RED = 4;
byte key[4];
bool haveKey;

void blink(byte pin, byte times) {
  for (byte i = 0; i < times; i++) {
    digitalWrite(pin, HIGH);
    delay(150);
    digitalWrite(pin, LOW);
    delay(150);
  }
}

void setup() {
  Serial.begin(9600);
  SPI.begin();
  rfid.PCD_Init();
  pinMode(GREEN, OUTPUT);
  pinMode(RED, OUTPUT);
  haveKey = EEPROM.read(0) == 0x42;
  for (byte i = 0; i < 4; i++) key[i] = EEPROM.read(1 + i);
  Serial.println(haveKey ? F("Scan your key card.") : F("Scan a card to make it the key."));
}

void loop() {
  if (Serial.available()) {
    String cmd = Serial.readStringUntil('\n');
    cmd.trim();
    if (cmd == "forget") {
      EEPROM.update(0, 0);
      haveKey = false;
      Serial.println(F("Key forgotten. Scan a card to make it the key."));
      blink(RED, 3);
    }
  }
  if (!rfid.PICC_IsNewCardPresent() || !rfid.PICC_ReadCardSerial()) return;
  byte *id = rfid.uid.uidByte;
  if (!haveKey) {
    for (byte i = 0; i < 4; i++) {
      key[i] = id[i];
      EEPROM.update(1 + i, id[i]);
    }
    EEPROM.update(0, 0x42);
    haveKey = true;
    Serial.println(F("Saved as the key."));
    blink(GREEN, 3);
  } else if (memcmp(id, key, 4) == 0) {
    Serial.println(F("Welcome!"));
    digitalWrite(GREEN, HIGH);
    delay(1500);
    digitalWrite(GREEN, LOW);
  } else {
    Serial.println(F("Not the key."));
    blink(RED, 2);
  }
  rfid.PICC_HaltA();
}
