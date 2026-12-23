// Song box: plays tunes on the passive buzzer. Press the button for the next song.
// Wiring: passive buzzer + on pin 8, - to GND. Button from pin 2 to GND.
const byte BUZZER = 8, BUTTON = 2;
#define C4 262
#define D4 294
#define E4 330
#define F4 349
#define G4 392
#define A4 440
#define B4 494
#define C5 523
#define REST 0
// note, length in eighths
const int ODE[] PROGMEM = {E4,2, E4,2, F4,2, G4,2, G4,2, F4,2, E4,2, D4,2, C4,2, C4,2, D4,2, E4,2, E4,3, D4,1, D4,4};
const int TWINKLE[] PROGMEM = {C4,2, C4,2, G4,2, G4,2, A4,2, A4,2, G4,4, F4,2, F4,2, E4,2, E4,2, D4,2, D4,2, C4,4};
const int SAINTS[] PROGMEM = {C4,2, E4,2, F4,2, G4,8, C4,2, E4,2, F4,2, G4,8, C4,2, E4,2, F4,2, G4,4, E4,4, C4,4, E4,4, D4,8};
const int *const SONGS[] = {ODE, TWINKLE, SAINTS};
const byte LENGTHS[] = {sizeof(ODE) / 4, sizeof(TWINKLE) / 4, sizeof(SAINTS) / 4};
const char *const NAMES[] = {"Ode to Joy", "Twinkle Twinkle", "When the Saints"};
byte song = 0;

bool pressed() { return digitalRead(BUTTON) == LOW; }

void setup() {
  Serial.begin(9600);
  pinMode(BUTTON, INPUT_PULLUP);
}

void loop() {
  Serial.print(F("Playing: "));
  Serial.println(NAMES[song]);
  for (byte i = 0; i < LENGTHS[song]; i++) {
    int note = pgm_read_word(&SONGS[song][i * 2]);
    int len = pgm_read_word(&SONGS[song][i * 2 + 1]) * 150;
    if (note != REST) tone(BUZZER, note, len * 9 / 10);
    unsigned long t = millis();
    while (millis() - t < (unsigned long)len) {
      if (pressed()) break;
    }
    if (pressed()) break;
  }
  noTone(BUZZER);
  while (pressed()) {}
  delay(600);
  song = (song + 1) % 3;
}
