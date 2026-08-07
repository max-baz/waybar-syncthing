# waybar-syncthing

Syncthing module for [waybar](https://github.com/Alexays/Waybar)

## Usage

After installing, add this to `~/.config/waybar/config`:

```jsonc
{
	// ...
	"modules-right": [
		// ...
		"custom/syncthing"
	],
	"custom/syncthing": {
		"format": " {} ",
		"return-type": "json",
		"tooltip": true,
		"exec": "waybar-syncthing --api-key YOUR_KEY_HERE"
	}
}
```

Customize appearance in `~/.config/waybar/style.css`:

```css
.waybar-syncthing {
	/* common styles */
}
.waybar-syncthing:not(.done) {
	/* styles when sync is not ended */
}
.waybar-syncthing.done {
	/* styles when sync is ended */
}
```
