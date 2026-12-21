// Ashcord FixSpotifyEmbeds: Spotify embeds play at a share of their own
// volume, because at full volume they're far louder than the rest of Discord.
// Runs in every frame of Discord's web views; does nothing outside Spotify.
(function () {
  if (location.hostname !== 'open.spotify.com') return;
  var scale = __ASHCORD_VOLUME__;
  var proto = window.HTMLMediaElement && window.HTMLMediaElement.prototype;
  var volume = proto && Object.getOwnPropertyDescriptor(proto, 'volume');
  if (!volume || !volume.get || !volume.set || !(scale > 0)) return;
  var clamp = function (v) { return Math.min(1, Math.max(0, v)); };
  // Players that set a volume get it scaled; the page still reads its own.
  var scaled = new WeakSet();
  Object.defineProperty(proto, 'volume', {
    configurable: true,
    enumerable: volume.enumerable,
    get: function () { return clamp(volume.get.call(this) / scale); },
    set: function (v) {
      scaled.add(this);
      volume.set.call(this, clamp(v * scale));
    }
  });
  // Players that never set one start at full volume: scale it once.
  document.addEventListener('play', function (e) {
    var el = e.target;
    if (el instanceof HTMLMediaElement && !scaled.has(el)) {
      scaled.add(el);
      volume.set.call(el, clamp(volume.get.call(el) * scale));
    }
  }, true);
})();
