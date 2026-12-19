# T

```html
<div id="vis"></div>
<script>
  var spec = {
    "data": {"values": [{"a": "A", "b": 28}, {"a": "B", "b": 55}]},
    "mark": "bar",
    "encoding": {"x": {"field": "a", "type": "nominal"}, "y": {"field": "b", "type": "quantitative"}}
  };
  vegaEmbed('#vis', spec);
</script>
```
