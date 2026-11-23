# geoip-extract-date: <!-- $geoip-extract-date -->
# geoip-extract-timestamp: <!-- $geoip-extract-timestamp -->
# geoip-extract-result-v4: <!-- $geoip-extract-result-v4 -->
# geoip-extract-result-v6: <!-- $geoip-extract-result-v6 -->

/ipv6 firewall address-list
remove [find where list="cn"]
<!-- geoip-extract-loop-begin -->
add address=<!-- $geoip-extract-item --> list=cn <!-- if $geoip-extract-item-comment | 'comment="$geoip-extract-item-comment"' -->
<!-- geoip-extract-loop-end -->
