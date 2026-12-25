document.querySelectorAll('.sparkwrap').forEach(function (wrap) {
  var svg = wrap.querySelector('svg'), tip = wrap.querySelector('.sparktip');
  var cross = svg.querySelector('.cross');
  var pts = JSON.parse(svg.dataset.pts);   // [[x,y,t,hz], …]
  if (!pts.length) return;
  svg.addEventListener('mousemove', function (ev) {
    var r = svg.getBoundingClientRect(), x = ev.clientX - r.left;
    var best = pts[0];
    for (var i = 1; i < pts.length; i++)
      if (Math.abs(pts[i][0] - x) < Math.abs(best[0] - x)) best = pts[i];
    cross.setAttribute('x1', best[0]); cross.setAttribute('x2', best[0]);
    cross.style.visibility = 'visible';
    tip.style.display = 'block';
    tip.style.left = Math.min(best[0] + 8, r.width - 90) + 'px';
    tip.style.top = '-4px';
    tip.textContent = best[2].toFixed(2) + ' s · ' + Math.round(best[3]) + ' Hz';
  });
  svg.addEventListener('mouseleave', function () {
    cross.style.visibility = 'hidden'; tip.style.display = 'none';
  });
});
