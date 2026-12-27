// Stops a script from changing what every object inherits. Tauri has a setting
// for this, but it also reaches into YouTube's frame and breaks its player.
Object.freeze(Object.prototype);

export {};
