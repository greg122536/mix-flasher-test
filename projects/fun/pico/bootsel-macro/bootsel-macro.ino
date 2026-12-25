// Macro button: press the Pico's BOOTSEL button and it types a saved line on your own computer,
// like a tiny programmable keyboard (the same idea as a "rubber ducky", for your own use).
// Set the line in a serial monitor (115200): type it and press Enter. It's kept when unplugged.
// End the line with \n to also press Enter. Nothing to wire.
// Don't save passwords in it: anyone who holds the Pico can read what it types.
#include <Keyboard.h>
#include <EEPROM.h>

const int SIZE = 250;
char text[SIZE + 1];

void load() {
  for (int i = 0; i < SIZE; i++) text[i] = EEPROM.read(i);
  text[SIZE] = 0;
  if ((uint8_t)text[0] == 0xFF) strcpy(text, "Hello from my Pico!");
}

void setup() {
  Serial.begin(115200);
  EEPROM.begin(SIZE + 1);
  load();
  pinMode(LED_BUILTIN, OUTPUT);
  Keyboard.begin();
}

void loop() {
  if (Serial.available()) {
    String line = Serial.readStringUntil('\n');
    line.trim();
    if (line.length()) {
      line.toCharArray(text, SIZE + 1);
      for (int i = 0; i <= SIZE; i++) EEPROM.write(i, i < (int)strlen(text) + 1 ? text[i] : 0);
      EEPROM.commit();
      Serial.printf("Saved: %s\n", text);
    }
  }
  if (BOOTSEL) {
    digitalWrite(LED_BUILTIN, HIGH);
    String t = text;
    bool enter = t.endsWith("\\n");
    if (enter) t.remove(t.length() - 2);
    Keyboard.print(t);
    if (enter) Keyboard.write(KEY_RETURN);
    while (BOOTSEL) delay(10);
    digitalWrite(LED_BUILTIN, LOW);
  }
}
