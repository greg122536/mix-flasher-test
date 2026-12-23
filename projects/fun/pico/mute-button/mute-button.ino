// Mute button: a big button that mutes and unmutes this computer's sound (a media key, like
// the one on many keyboards). Plug the Pico into the computer you want it to control.
// Wiring: a button from GP15 to GND. The Pico's LED shows when it's pressed.
#include <Keyboard.h>
const int BUTTON = 15;

void setup() {
  pinMode(BUTTON, INPUT_PULLUP);
  pinMode(LED_BUILTIN, OUTPUT);
  Keyboard.begin();
}

void loop() {
  if (digitalRead(BUTTON) == LOW) {
    digitalWrite(LED_BUILTIN, HIGH);
    Keyboard.consumerPress(KEY_MUTE);
    delay(30);
    Keyboard.consumerRelease();
    while (digitalRead(BUTTON) == LOW) delay(5);
    digitalWrite(LED_BUILTIN, LOW);
    delay(50);
  }
}
