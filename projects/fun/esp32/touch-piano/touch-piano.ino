// Touch piano (original ESP32 and ESP32-S3): touch the wires to play notes.
// Wiring: a short wire on each touch pin (ESP32: 4, 15, 13, 12, 14, 27, 33, 32;
// S3: 1 to 8). A passive buzzer + on pin 25 (ESP32) or 18 (S3), - to GND.
#if !SOC_TOUCH_SENSOR_SUPPORTED
#error "This board has no touch pins: it works on the original ESP32 and the ESP32-S3."
#endif
#if defined(CONFIG_IDF_TARGET_ESP32S3)
const int PADS[8] = {1, 2, 3, 4, 5, 6, 7, 8};
const int BUZZER = 18;
#else
const int PADS[8] = {4, 15, 13, 12, 14, 27, 33, 32};
const int BUZZER = 25;
#endif
const int NOTES[8] = {262, 294, 330, 349, 392, 440, 494, 523};
uint32_t baseline[8];

void setup() {
  Serial.begin(115200);
  delay(300);
  for (int i = 0; i < 8; i++) baseline[i] = touchRead(PADS[i]);
  Serial.println("Touch piano ready. Don't touch the wires while it starts.");
}

void loop() {
  int playing = -1;
  for (int i = 0; i < 8; i++) {
    uint32_t v = touchRead(PADS[i]);
#if defined(CONFIG_IDF_TARGET_ESP32S3)
    bool touched = v > baseline[i] * 13 / 10;  // S3 readings go up when touched
#else
    bool touched = v < baseline[i] * 7 / 10;   // ESP32 readings go down
#endif
    if (touched) playing = i;
  }
  if (playing >= 0) tone(BUZZER, NOTES[playing]);
  else noTone(BUZZER);
  delay(15);
}
