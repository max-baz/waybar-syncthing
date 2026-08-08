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
		"format": "{icon}{text}",
		"format-icons": {
			"progress": " ",
			// to hide module when done, remove this line
			"done": "   "
		},
		"return-type": "json",
		"tooltip": true,
		"exec": "waybar-syncthing --api-key YOUR_KEY_HERE"
	}
}
```

Available CLI options:

- `--api-key` - key itself or path to file with key
- `--base-url` - base Syncthing API url

Customize appearance in `~/.config/waybar/style.css`:

```css
#custom-syncthing {
	/* common styles */
}
#custom-syncthing.progress {
	/* styles when sync is in progress */
}
#custom-syncthing.done {
	/* styles when sync is ended */
}
```
