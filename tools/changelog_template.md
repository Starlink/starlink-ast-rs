{% if render_title %}
## [{{ versiondata.version }}] - {{ versiondata.date }}

{% endif %}
{% for section, _ in sections.items() %}
{% if sections[section] %}
{% for category, val in definitions.items() if category in sections[section] %}
### {{ definitions[category]['name'] }}

{% for text, values in sections[section][category].items() %}
- {{ text }}
{% endfor %}

{% endfor %}
{% else %}
No significant changes.

{% endif %}
{% endfor %}
[{{ versiondata.version }}]: https://github.com/Starlink/starlink-ast-rs/releases/tag/{{ versiondata.name }}-v{{ versiondata.version }}
{#- The line break and the blank line before the previous release. #}
{{- "\n\n" }}
