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

Available CLI options:

- `--api-key` - key itself or path to file with key
- `--base-url` - base Syncthing API url
- `--hide-done` - hide status when all devices are in sync. You may want to use `"format": "{}"` in config

Customize appearance in `~/.config/waybar/style.css`:

```css
#custom-syncthing {
	/* common styles */
}
#custom-syncthing:not(.done) {
	/* styles when sync is not ended */
}
#custom-syncthing.done {
	/* styles when sync is ended */
}
```
