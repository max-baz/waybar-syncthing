# waybar-syncthing

Syncthing module for [Waybar](https://github.com/Alexays/Waybar).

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
			"done": "   ",
			"disconnected": "   ",
			"offline": "   ",
		},
		"return-type": "json",
		"tooltip": true,
		"exec": "waybar-syncthing --api-key /path/to/api-key-file"
	}
}
```

Available CLI options:

- `--api-key` - key itself or path to file with key
- `--base-url` - base Syncthing API URL

Customize appearance in `~/.config/waybar/style.css`:

```css
#custom-syncthing {
	/* common styles */
}
#custom-syncthing.progress {
	/* styles when sync is in progress */
}
#custom-syncthing.done {
	/* styles when synchronization is complete */
}
#custom-syncthing.disconnected {
	/* styles when no devices are connected */
}
#custom-syncthing.offline {
	/* styles when syncthing is offline */
}
```
