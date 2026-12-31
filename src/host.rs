// host — part of the laghu compiler (module map in main.rs).
use crate::*;
use std::collections::BTreeSet;
use std::fmt::Write as _;

// --- Kotlin host generation ---

pub(crate) fn kotlin_template(gen: &Gen, s: &str) -> String {
    // "${state.tempF}°F" -> "${nativeGetTempF()}°F"; "${displayTemp(state)}" -> "${nativeDisplayTemp()}"
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start].replace('"', "\\\""));
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let inner = after[..end].trim();
                out.push_str("${");
                out.push_str(&kotlin_inner(gen, inner));
                out.push('}');
                rest = &after[end + 1..];
            }
            None => { out.push_str(after); rest = ""; }
        }
    }
    out.push_str(&rest.replace('"', "\\\""));
    format!("\"{}\"", out)
}

pub(crate) fn kotlin_inner(gen: &Gen, inner: &str) -> String {
    if let Some(field) = inner.strip_prefix("state.") {
        if let Some(list_field) = field.strip_suffix(".count") {
            if gen.field_elem(list_field).is_some() || gen.field_map(list_field).is_some() || gen.field_set(list_field).is_some() {
                return format!("nativeGet{}Count()", cap_first(list_field));
            }
        }
        if gen.fields.iter().any(|f| f.name == field) {
            return format!("nativeGet{}()", cap_first(field));
        }
    }
    if let Some(open) = inner.find('(') {
        let fname = &inner[..open];
        if gen.fun_rets.contains_key(fname) {
            return format!("native{}()", cap_first(fname));
        }
        // Lab intrinsics usable in draw text map to host externals.
        match fname {
            "labNavDepth" => return "nativeNavDepth()".into(),
            "labCurrentScreen" => return "nativeCurrentScreen()".into(),
            _ => {}
        }
    }
    inner.to_string()
}

pub(crate) fn kotlin_expr(gen: &Gen, e: &Expr) -> String {
    match e {
        Expr::Str(s) => kotlin_template(gen, s),
        Expr::Int(n) => format!("{}L", n),
        Expr::Float(f) => float_lit(*f),
        Expr::Bool(b) => b.to_string(),
        Expr::Dp(v) => format!("{}", *v as i64),
        Expr::Ident(name, _, _) => name.clone(),
        Expr::Field(base, field) => {
            if field == "count" {
                if let Expr::Field(b2, f2) = &**base {
                    if let Expr::Ident(v, _, _) = &**b2 {
                        if v == "state" && gen.field_elem(f2).is_some() {
                            return format!("nativeGet{}Count()", cap_first(f2));
                        }
                    }
                }
            }
            if let Expr::Ident(v, _, _) = &**base {
                if v == "state" { return format!("nativeGet{}()", cap_first(field)); }
            }
            format!("{}.{}", kotlin_expr(gen, base), field)
        }
        Expr::Index(base, idx) => {
            if let Expr::Field(b2, f2) = &**base {
                if let Expr::Ident(v, _, _) = &**b2 {
                    if v == "state" && gen.field_elem(f2).is_some() {
                        return format!("nativeGet{}()[{}]", cap_first(f2), kotlin_expr(gen, idx));
                    }
                }
            }
            "\"\"".into()
        }
        Expr::Call(f, _args, _, _) => {
            if let Expr::Ident(name, _, _) = &**f {
                return format!("native{}()", cap_first(name));
            }
            "\"\"".into()
        }
        Expr::Binary(a, op, b) => format!("({} {} {})", kotlin_expr(gen, a), op, kotlin_expr(gen, b)),
        Expr::Unary(op, b) => format!("({}{})", op, kotlin_expr(gen, b)),
        _ => "\"\"".into(),
    }
}

/// Material, spacing, switch-colour and window-appearance host
/// support (0.31.0 generic update). Generated only for apps using
/// those surfaces. Android's platform shadow light cannot be
/// moved: direction is expressed by offsetting the view outline
/// that casts the shadow, softness by the ambient/spot balance
/// plus effective elevation. That ceiling is documented rather
/// than hidden behind a fake blur radius.
pub(crate) const MATERIAL_HOST: &str = r##"
// Laghu material host: surface, border, top-edge light, outline
// shadow direction/softness, stack/flow gaps, switch token
// colours, and the windowBackground status-icon contract.
class LaghuMaterialDrawable : android.graphics.drawable.Drawable() {
    var surface: Int = 0
    var radiusPx: Float = 0f
    var topEdge: Int = 0
    var topEdgePx: Float = 0f
    var border: Int = 0
    var borderPx: Float = 0f
    private var alphaValue: Int = 255
    private var colorFilterValue: android.graphics.ColorFilter? = null
    private val paint = android.graphics.Paint(android.graphics.Paint.ANTI_ALIAS_FLAG)
    override fun draw(canvas: android.graphics.Canvas) {
        val b = bounds
        if (b.width() <= 0 || b.height() <= 0) return
        val r = radiusPx.coerceIn(0f, minOf(b.width(), b.height()) / 2f)
        if (android.graphics.Color.alpha(surface) > 0) {
            paint.style = android.graphics.Paint.Style.FILL
            paint.color = surface
            paint.alpha = (android.graphics.Color.alpha(surface) * alphaValue) / 255
            paint.colorFilter = colorFilterValue
            canvas.drawRoundRect(android.graphics.RectF(b), r, r, paint)
        }
        if (borderPx > 0f && android.graphics.Color.alpha(border) > 0) {
            paint.style = android.graphics.Paint.Style.STROKE
            paint.strokeWidth = borderPx
            paint.color = border
            paint.alpha = (android.graphics.Color.alpha(border) * alphaValue) / 255
            paint.colorFilter = colorFilterValue
            val inset = borderPx / 2f
            canvas.drawRoundRect(
                android.graphics.RectF(b.left + inset, b.top + inset, b.right - inset, b.bottom - inset),
                (r - inset).coerceAtLeast(0f), (r - inset).coerceAtLeast(0f), paint)
        }
        if (topEdgePx > 0f && android.graphics.Color.alpha(topEdge) > 0) {
            paint.style = android.graphics.Paint.Style.STROKE
            paint.strokeWidth = topEdgePx * 2f
            paint.color = topEdge
            paint.alpha = (android.graphics.Color.alpha(topEdge) * alphaValue) / 255
            paint.colorFilter = colorFilterValue
            val save = canvas.save()
            // Clip to the top band so only the upper arc/edge is
            // lit; the rest of the rounded rect stays unlit.
            canvas.clipRect(b.left, b.top, b.right, b.top + maxOf(topEdgePx, r * 0.72f).toInt() + 1)
            val inset = topEdgePx
            canvas.drawRoundRect(
                android.graphics.RectF(b.left + inset, b.top + inset, b.right - inset, b.bottom - inset),
                (r - inset).coerceAtLeast(0f), (r - inset).coerceAtLeast(0f), paint)
            canvas.restoreToCount(save)
        }
        paint.colorFilter = null
    }
    override fun setAlpha(alpha: Int) { alphaValue = alpha.coerceIn(0, 255); invalidateSelf() }
    override fun getAlpha(): Int = alphaValue
    override fun setColorFilter(colorFilter: android.graphics.ColorFilter?) {
        colorFilterValue = colorFilter; invalidateSelf()
    }
    @Deprecated("Deprecated in Java")
    override fun getOpacity(): Int =
        if (android.graphics.Color.alpha(surface) == 255) android.graphics.PixelFormat.OPAQUE
        else android.graphics.PixelFormat.TRANSLUCENT
}
class LaghuMaterialOutline(
    private val radiusPx: Float,
    private val dxPx: Int,
    private val dyPx: Int
) : android.view.ViewOutlineProvider() {
    override fun getOutline(view: View, outline: android.graphics.Outline) {
        outline.setRoundRect(dxPx, dyPx, view.width + dxPx, view.height + dyPx, radiusPx)
        outline.alpha = 1f
    }
}
class LaghuFlowLayout(context: Context) : ViewGroup(context) {
    var gapXPx: Int = 0
    var gapYPx: Int = 0
    init {
        clipChildren = false
        clipToPadding = false
    }
    fun setGaps(xPx: Int, yPx: Int) {
        if (gapXPx != xPx || gapYPx != yPx) {
            gapXPx = xPx.coerceAtLeast(0); gapYPx = yPx.coerceAtLeast(0); requestLayout()
        }
    }
    override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        val widthMode = MeasureSpec.getMode(widthMeasureSpec)
        val widthSize = MeasureSpec.getSize(widthMeasureSpec)
        val available = if (widthMode == MeasureSpec.UNSPECIFIED) Int.MAX_VALUE / 4
            else (widthSize - paddingLeft - paddingRight).coerceAtLeast(0)
        var x = 0
        var y = 0
        var rowHeight = 0
        var widest = 0
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            if (child.visibility == View.GONE) continue
            val lp = child.layoutParams
            val margins = lp as? MarginLayoutParams
            val ml = margins?.leftMargin ?: 0
            val mr = margins?.rightMargin ?: 0
            val mt = margins?.topMargin ?: 0
            val mb = margins?.bottomMargin ?: 0
            val childWidthSpec = when {
                lp.width >= 0 -> MeasureSpec.makeMeasureSpec(lp.width, MeasureSpec.EXACTLY)
                lp.width == LayoutParams.MATCH_PARENT && available < Int.MAX_VALUE / 8 ->
                    MeasureSpec.makeMeasureSpec((available - ml - mr).coerceAtLeast(0), MeasureSpec.EXACTLY)
                available < Int.MAX_VALUE / 8 ->
                    MeasureSpec.makeMeasureSpec((available - ml - mr).coerceAtLeast(0), MeasureSpec.AT_MOST)
                else -> MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
            }
            val childHeightSpec = if (lp.height >= 0)
                MeasureSpec.makeMeasureSpec(lp.height, MeasureSpec.EXACTLY)
            else MeasureSpec.makeMeasureSpec(0, MeasureSpec.UNSPECIFIED)
            child.measure(childWidthSpec, childHeightSpec)
            val childWidth = child.measuredWidth + ml + mr
            val childHeight = child.measuredHeight + mt + mb
            if (x > 0 && x + gapXPx + childWidth > available) {
                widest = maxOf(widest, x)
                y += rowHeight + gapYPx
                x = 0
                rowHeight = 0
            }
            x += (if (x > 0) gapXPx else 0) + childWidth
            rowHeight = maxOf(rowHeight, childHeight)
            widest = maxOf(widest, x)
        }
        val desiredWidth = widest + paddingLeft + paddingRight
        val desiredHeight = y + rowHeight + paddingTop + paddingBottom
        setMeasuredDimension(
            resolveSize(desiredWidth, widthMeasureSpec),
            resolveSize(desiredHeight, heightMeasureSpec))
    }
    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val available = (right - left - paddingLeft - paddingRight).coerceAtLeast(0)
        var x = paddingLeft
        var y = paddingTop
        var rowHeight = 0
        var firstInRow = true
        for (i in 0 until childCount) {
            val child = getChildAt(i)
            if (child.visibility == View.GONE) continue
            val margins = child.layoutParams as? MarginLayoutParams
            val ml = margins?.leftMargin ?: 0
            val mr = margins?.rightMargin ?: 0
            val mt = margins?.topMargin ?: 0
            val mb = margins?.bottomMargin ?: 0
            val childWidth = child.measuredWidth + ml + mr
            val childHeight = child.measuredHeight + mt + mb
            if (!firstInRow && x - paddingLeft + gapXPx + childWidth > available) {
                y += rowHeight + gapYPx
                x = paddingLeft
                rowHeight = 0
                firstInRow = true
            }
            if (!firstInRow) x += gapXPx
            child.layout(x + ml, y + mt, x + ml + child.measuredWidth, y + mt + child.measuredHeight)
            x += childWidth
            rowHeight = maxOf(rowHeight, childHeight)
            firstInRow = false
        }
    }
}
object LaghuMaterial {
    fun dp(view: View, value: Float): Int =
        (value.coerceAtLeast(0f) * view.resources.displayMetrics.density + 0.5f).toInt()
    fun dpSigned(view: View, value: Float): Int =
        (value * view.resources.displayMetrics.density).toInt()
    private fun withAlpha(color: Int, alpha: Float): Int {
        val a = (alpha.coerceIn(0f, 1f) * 255f).toInt()
        return (a shl 24) or (color and 0x00FFFFFF)
    }
    private fun luminance(color: Int): Double {
        fun lin(c: Int): Double {
            val v = c / 255.0
            return if (v <= 0.03928) v / 12.92 else Math.pow((v + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * lin(android.graphics.Color.red(color)) +
            0.7152 * lin(android.graphics.Color.green(color)) +
            0.0722 * lin(android.graphics.Color.blue(color))
    }
    private fun lighten(color: Int, amount: Float): Int {
        fun mix(c: Int): Int = (c + (255 - c) * amount).toInt().coerceIn(0, 255)
        return android.graphics.Color.argb(
            android.graphics.Color.alpha(color),
            mix(android.graphics.Color.red(color)),
            mix(android.graphics.Color.green(color)),
            mix(android.graphics.Color.blue(color)))
    }
    fun apply(
        view: View, drawable: LaghuMaterialDrawable, surface: Int,
        radiusDp: Float, elevationDp: Float, shadowColor: Int, shadowAlpha: Float,
        shadowDxDp: Float, shadowDyDp: Float, shadowSoftness: Float,
        shadowDirection: String, topEdgeColor: Int, topEdgeWidthDp: Float,
        borderColor: Int, borderWidthDp: Float
    ) {
        val density = view.resources.displayMetrics.density
        val radius = radiusDp.coerceAtLeast(0f)
        val elevation = elevationDp.coerceAtLeast(0f)
        val softness = shadowSoftness.coerceIn(0f, 1f)
        drawable.surface = surface
        drawable.radiusPx = radius * density
        drawable.border = borderColor
        drawable.borderPx = borderWidthDp.coerceAtLeast(0f) * density
        // Dark elevation is never colour-only: an elevated surface
        // with no explicit top edge gets a derived lighter edge.
        drawable.topEdge = when {
            topEdgeColor != 0 -> topEdgeColor
            elevation > 0f && android.graphics.Color.alpha(surface) > 0 ->
                lighten(surface, if (luminance(surface) < 0.35) 0.30f else 0.55f)
            else -> 0
        }
        drawable.topEdgePx = when {
            topEdgeWidthDp > 0f -> topEdgeWidthDp * density
            drawable.topEdge != 0 -> density
            else -> 0f
        }
        if (view.background !== drawable) view.background = drawable
        drawable.invalidateSelf()
        view.clipToOutline = false
        if (view is android.widget.Button) view.stateListAnimator = null
        val directionDistance = elevation * 0.38f
        var dx = shadowDxDp
        var dy = shadowDyDp
        if (dx == 0f && dy == 0f) {
            when (shadowDirection) {
                "down" -> dy = directionDistance
                "downRight" -> { dx = directionDistance * 0.72f; dy = directionDistance }
                "downLeft" -> { dx = -directionDistance * 0.72f; dy = directionDistance }
                "right" -> dx = directionDistance
                "left" -> dx = -directionDistance
                "up" -> dy = -directionDistance
                "upRight" -> { dx = directionDistance * 0.72f; dy = -directionDistance }
                "upLeft" -> { dx = -directionDistance * 0.72f; dy = -directionDistance }
            }
        }
        view.outlineProvider = LaghuMaterialOutline(
            radius * density, (dx * density).toInt(), (dy * density).toInt())
        view.elevation = elevation * (0.78f + 0.44f * softness) * density
        if (Build.VERSION.SDK_INT >= 28) {
            val base = if (shadowColor == 0) android.graphics.Color.BLACK else shadowColor
            val alpha = shadowAlpha.coerceIn(0f, 1f)
            // Softness shifts weight from the harder spot shadow
            // to the diffuse ambient shadow. Android still owns
            // the final blur and theme shadow alphas.
            view.outlineAmbientShadowColor = withAlpha(base, alpha * (0.30f + 0.70f * softness))
            view.outlineSpotShadowColor = withAlpha(base, alpha * (1f - 0.58f * softness))
        }
    }
    fun gap(layout: LinearLayout, gapDp: Float, vertical: Boolean) {
        val px = dp(layout, gapDp)
        if (px <= 0) {
            layout.showDividers = LinearLayout.SHOW_DIVIDER_NONE
            layout.dividerDrawable = null
            return
        }
        val divider = android.graphics.drawable.GradientDrawable()
        divider.setColor(0)
        if (vertical) divider.setSize(1, px) else divider.setSize(px, 1)
        layout.dividerDrawable = divider
        layout.dividerPadding = 0
        layout.showDividers = LinearLayout.SHOW_DIVIDER_MIDDLE
    }
    private fun stateList(checked: Int, unchecked: Int): android.content.res.ColorStateList {
        val disabled = withAlpha(unchecked, 0.45f)
        return android.content.res.ColorStateList(
            arrayOf(
                intArrayOf(android.R.attr.state_checked),
                intArrayOf(-android.R.attr.state_enabled),
                intArrayOf()
            ),
            intArrayOf(checked, disabled, unchecked))
    }
    fun switchColors(
        view: android.widget.Switch,
        thumbColor: Int, checkedThumbColor: Int,
        trackColor: Int, checkedTrackColor: Int
    ) {
        view.thumbTintList = stateList(checkedThumbColor, thumbColor)
        view.trackTintList = stateList(checkedTrackColor, trackColor)
    }
    fun window(activity: Activity, root: View?, color: Int, mode: String) {
        activity.window.decorView.setBackgroundColor(color)
        root?.setBackgroundColor(color)
        activity.window.statusBarColor = color
        activity.window.navigationBarColor = color
        val lum = luminance(color)
        val blackContrast = (lum + 0.05) / 0.05
        val whiteContrast = 1.05 / (lum + 0.05)
        val darkIcons = when (mode) {
            "dark" -> true
            "light" -> false
            else -> blackContrast >= whiteContrast
        }
        if (Build.VERSION.SDK_INT >= 30) {
            val mask = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
            activity.window.insetsController?.setSystemBarsAppearance(if (darkIcons) mask else 0, mask)
        } else {
            @Suppress("DEPRECATION")
            var flags = activity.window.decorView.systemUiVisibility
            @Suppress("DEPRECATION")
            val lightFlags = View.SYSTEM_UI_FLAG_LIGHT_STATUS_BAR or View.SYSTEM_UI_FLAG_LIGHT_NAVIGATION_BAR
            flags = if (darkIcons) flags or lightFlags else flags and lightFlags.inv()
            @Suppress("DEPRECATION")
            activity.window.decorView.systemUiVisibility = flags
        }
    }
}
"##;

pub(crate) struct KGen<'a> { pub(crate) gen: &'a Gen<'a>, pub(crate) counter: usize, pub(crate) event_idx: usize, pub(crate) canvas_idx: usize, pub(crate) row_action_idx: usize, pub(crate) parent_stack: Vec<String> }
impl<'a> KGen<'a> {
    pub(crate) fn fresh(&mut self) -> String { self.counter += 1; format!("v{}", self.counter) }
    pub(crate) fn arg_str(&self, node: &UiNode, name: &str) -> Option<String> {
        node.args.iter().find(|a| a.name.as_deref() == Some(name))
            .and_then(|a| match &a.expr { Expr::Str(v) => Some(v.clone()), _ => None })
    }

    /// Dynamic style (0.31.0): a colour argument is a literal
    /// (named/hex, compile-time) or any String expression over
    /// state (a token field or a String-returning fun of state),
    /// parsed at runtime with a labelled fallback. This is the
    /// semantic-token seam: skins are token values computed in
    /// Laghu, never host constants.
    pub(crate) fn color_expr(&self, node: &UiNode, name: &str) -> Option<String> {
        let a = node.args.iter().find(|a| a.name.as_deref() == Some(name))?;
        match &a.expr {
            Expr::Str(v) => Some(self.color_kotlin(v)),
            e => Some(format!("(try {{ android.graphics.Color.parseColor({}.toString()) }} catch (e: Exception) {{ 0xFF000000.toInt() }})",
                kotlin_expr(self.gen, e))),
        }
    }
    pub(crate) fn arg_int(&self, node: &UiNode, name: &str) -> Option<i64> {
        node.args.iter().find(|a| a.name.as_deref() == Some(name)).and_then(|a| match &a.expr {
            Expr::Int(n) => Some(*n), Expr::Dp(v) => Some(*v as i64), _ => None,
        })
    }
    pub(crate) fn has_arg(&self, node: &UiNode, name: &str) -> bool {
        node.args.iter().any(|a| a.name.as_deref() == Some(name))
    }
    /// Numeric token expression (0.31.0 generic update): radius,
    /// elevation, gaps and padding accept literals, Int/F64 state
    /// fields, numeric functions of state, and arithmetic over
    /// them. The checker rejects non-numeric shapes (E4012).
    pub(crate) fn num_expr(&self, node: &UiNode, name: &str, default: f64) -> String {
        match node.args.iter().find(|a| a.name.as_deref() == Some(name)) {
            Some(a) => format!("(({}) as Number).toFloat()", kotlin_expr(self.gen, &a.expr)),
            None => format!("{}f", default),
        }
    }
    pub(crate) fn num_expr_first(&self, node: &UiNode, names: &[&str], default: f64) -> String {
        for name in names {
            if self.has_arg(node, name) { return self.num_expr(node, name, default); }
        }
        format!("{}f", default)
    }
    pub(crate) fn has_material_args(&self, node: &UiNode) -> bool {
        ["radius", "elevation", "shadowColor", "shadowAlpha", "shadowDx", "shadowDy",
         "shadowSoftness", "shadowDirection", "topEdgeColor", "topEdgeWidth",
         "borderColor", "borderWidth"].iter().any(|name| self.has_arg(node, name))
    }
    /// One LaghuMaterial.apply call for a view/drawable pair.
    /// `surface` is a Kotlin colour expression; absent optional
    /// colours pass 0, which the helper reads as derived/default.
    pub(crate) fn material_call(&self, node: &UiNode, v: &str, drawable: &str,
                                 surface: &str, radius_default: f64,
                                 elevation_default: f64) -> String {
        self.material_call_elevation(node, v, drawable, surface, radius_default,
            &self.num_expr(node, "elevation", elevation_default))
    }
    pub(crate) fn material_call_elevation(&self, node: &UiNode, v: &str, drawable: &str,
                                 surface: &str, radius_default: f64,
                                 elevation_expr: &str) -> String {
        let direction = self.arg_str(node, "shadowDirection").unwrap_or_else(|| "down".into());
        format!(
            "LaghuMaterial.apply({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, \"{}\", {}, {}, {}, {})",
            v, drawable, surface,
            self.num_expr(node, "radius", radius_default),
            elevation_expr,
            self.color_expr(node, "shadowColor").unwrap_or_else(|| "0".into()),
            self.num_expr(node, "shadowAlpha", 0.32),
            self.num_expr(node, "shadowDx", 0.0),
            self.num_expr(node, "shadowDy", 0.0),
            self.num_expr(node, "shadowSoftness", 0.5),
            c_escape(&direction),
            self.color_expr(node, "topEdgeColor").unwrap_or_else(|| "0".into()),
            self.num_expr(node, "topEdgeWidth", 0.0),
            self.color_expr(node, "borderColor").unwrap_or_else(|| "0".into()),
            self.num_expr(node, "borderWidth", 0.0))
    }
    /// Create a persistent material drawable for `v` and keep it
    /// current from token expressions. Used directly by controls
    /// whose surface colour is computed (chip/segmented/progress).
    pub(crate) fn apply_material_surface(&mut self, node: &UiNode, v: &str, surface: &str,
                                          radius_default: f64, elevation_default: f64,
                                          out: &mut String, indent: &str) -> String {
        let drawable = self.fresh();
        let _ = writeln!(out, "{}val {} = LaghuMaterialDrawable()", indent, drawable);
        let call = self.material_call(node, v, &drawable, surface, radius_default, elevation_default);
        let _ = writeln!(out, "{}{}", indent, call);
        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, call);
        drawable
    }
    /// Directional padding from the spacing scale. Defaults are
    /// (start, top, end, bottom) in dp and only apply when the
    /// primitive declares a padding argument.
    pub(crate) fn apply_padding(&mut self, node: &UiNode, v: &str, defaults: (f64, f64, f64, f64),
                                 out: &mut String, indent: &str) {
        if !["padding", "paddingX", "paddingY", "paddingStart", "paddingEnd", "paddingTop", "paddingBottom"]
            .iter().any(|name| self.has_arg(node, name)) { return; }
        let start = self.num_expr_first(node, &["paddingStart", "paddingX", "padding"], defaults.0);
        let top = self.num_expr_first(node, &["paddingTop", "paddingY", "padding"], defaults.1);
        let end = self.num_expr_first(node, &["paddingEnd", "paddingX", "padding"], defaults.2);
        let bottom = self.num_expr_first(node, &["paddingBottom", "paddingY", "padding"], defaults.3);
        let stmt = format!("{}.setPaddingRelative(LaghuMaterial.dp({}, {}), LaghuMaterial.dp({}, {}), LaghuMaterial.dp({}, {}), LaghuMaterial.dp({}, {}))",
            v, v, start, v, top, v, end, v, bottom);
        let _ = writeln!(out, "{}{}", indent, stmt);
        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
    }
    /// Stack gap for a LinearLayout. `vertical` selects rowGap,
    /// otherwise columnGap; plain `gap` works for both.
    pub(crate) fn apply_gap(&mut self, node: &UiNode, v: &str, vertical: bool, default: f64,
                             out: &mut String, indent: &str) {
        let names: &[&str] = if vertical { &["rowGap", "gap"] } else { &["columnGap", "gap"] };
        if default <= 0.0 && !names.iter().any(|name| self.has_arg(node, name)) { return; }
        let gap = self.num_expr_first(node, names, default);
        let stmt = format!("LaghuMaterial.gap({}, {}, {})", v, gap, vertical);
        let _ = writeln!(out, "{}{}", indent, stmt);
        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
    }
    pub(crate) fn apply_no_clip(&self, v: &str, out: &mut String, indent: &str) {
        let _ = writeln!(out, "{}{}.clipChildren = false; {}.clipToPadding = false", indent, v, v);
    }
    /// Child layout after addView: `weight` in a row/column and
    /// `align = "start|center|end|fill"` / `tag = true` wrap-width
    /// placement. This is what lets a title push a Settings button
    /// to the far edge instead of crowding it.
    pub(crate) fn apply_child_layout(&mut self, node: &UiNode, v: &str, out: &mut String, indent: &str) {
        let tag = matches!(node.args.iter().find(|a| a.name.as_deref() == Some("tag")).map(|a| &a.expr),
            Some(Expr::Bool(true)));
        let align = self.arg_str(node, "align");
        if !self.has_arg(node, "weight") && !tag && align.is_none() { return; }
        let parent = self.parent_stack.last().map(|s| s.as_str()).unwrap_or("");
        let weight = self.num_expr(node, "weight", 0.0);
        let gravity = match align.as_deref() {
            Some("center") => "android.view.Gravity.CENTER",
            Some("end") => "android.view.Gravity.END",
            Some("fill") => "android.view.Gravity.FILL",
            _ => "android.view.Gravity.START",
        };
        if self.has_arg(node, "weight") && parent == "row" {
            let _ = writeln!(out, "{}{}.layoutParams = LinearLayout.LayoutParams(0, -2, {}).apply {{ gravity = {} }}",
                indent, v, weight, gravity);
        } else if self.has_arg(node, "weight") && parent == "column" {
            let _ = writeln!(out, "{}{}.layoutParams = LinearLayout.LayoutParams(-1, 0, {}).apply {{ gravity = {} }}",
                indent, v, weight, gravity);
        } else {
            let width = if align.as_deref() == Some("fill") { -1 } else { -2 };
            let _ = writeln!(out, "{}{}.layoutParams = LinearLayout.LayoutParams({}, -2).apply {{ gravity = {} }}",
                indent, v, width, gravity);
        }
    }
    /// Switch token colours: thumb/track in checked and
    /// unchecked states. Explicit arguments win; selected* and
    /// color/background are fallbacks so a skinned switch never
    /// falls back to the platform teal.
    pub(crate) fn apply_switch_colors(&mut self, node: &UiNode, v: &str, out: &mut String, indent: &str) {
        let thumb = self.color_expr(node, "thumbColor")
            .or_else(|| self.color_expr(node, "background"))
            .unwrap_or_else(|| "0xFFFFFFFF.toInt()".into());
        let checked_thumb = self.color_expr(node, "checkedThumbColor")
            .or_else(|| self.color_expr(node, "selectedColor"))
            .unwrap_or_else(|| "0xFFFFFFFF.toInt()".into());
        let track = self.color_expr(node, "trackColor")
            .or_else(|| self.color_expr(node, "background"))
            .unwrap_or_else(|| "0xFF9E9E9E.toInt()".into());
        let checked_track = self.color_expr(node, "checkedTrackColor")
            .or_else(|| self.color_expr(node, "selectedBackground"))
            .or_else(|| self.color_expr(node, "color"))
            .or_else(|| self.color_expr(node, "background"))
            .unwrap_or_else(|| "0xFF22356E.toInt()".into());
        let stmt = format!("LaghuMaterial.switchColors({}, {}, {}, {}, {})",
            v, thumb, checked_thumb, track, checked_track);
        let _ = writeln!(out, "{}{}", indent, stmt);
        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
    }
    /// Apply colour, material surface, window contract and
    /// visibility to a generated view, with retained updaters for
    /// dynamic token values. `text_color` false for containers.
    pub(crate) fn apply_style(&mut self, node: &UiNode, v: &str, out: &mut String, indent: &str, text_color: bool) {
        if text_color {
            if let Some(c) = self.color_expr(node, "color") {
                let _ = writeln!(out, "{}{}.setTextColor({})", indent, v, c);
                let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setTextColor({}) }}", indent, v, c);
            }
        }
        let bg = self.color_expr(node, "background").or_else(|| self.color_expr(node, "bg"));
        if bg.is_some() || self.has_material_args(node) {
            let surface = bg.unwrap_or_else(|| "0".into());
            self.apply_material_surface(node, v, &surface, 0.0, 0.0, out, indent);
        }
        // Window background + status-bar icon contrast contract:
        // windowBackground paints decor/root and both system bars;
        // icons are dark on a light bar and light on a dark bar,
        // chosen by measured contrast unless statusBarIcons pins
        // "dark" or "light" (the checker proves literal pins).
        if let Some(c) = self.color_expr(node, "windowBackground") {
            let mode = self.arg_str(node, "statusBarIcons").unwrap_or_else(|| "auto".into());
            let stmt = format!("LaghuMaterial.window(this, rootView, {}, \"{}\")", c, c_escape(&mode));
            let _ = writeln!(out, "{}{}", indent, stmt);
            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
        }
        if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("visible")) {
            let e = kotlin_expr(self.gen, &a.expr);
            let _ = writeln!(out, "{}{}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE", indent, v, e);
            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = if ({}) android.view.View.VISIBLE else android.view.View.GONE; if ({}.visibility != nv) {{ {}.visibility = nv; viewUpdates++ }} }}",
                indent, e, v, v);
        }
        if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("hideWhenEmpty")) {
            let e = kotlin_expr(self.gen, &a.expr);
            let _ = writeln!(out, "{}{}.visibility = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE", indent, v, e);
            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE; if ({}.visibility != nv) {{ {}.visibility = nv; viewUpdates++ }} }}",
                indent, e, v, v);
        }
    }
    /// Haptic tap (0.31.0): haptic = true, or a Bool expression
    /// over state so the app can offer a settings toggle. Returns
    /// a Kotlin statement prefix for a click listener body.
    pub(crate) fn haptic_stmt(&self, node: &UiNode, v: &str) -> String {
        match node.args.iter().find(|a| a.name.as_deref() == Some("haptic")) {
            Some(a) => format!("if ({}) {}.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP); ",
                kotlin_expr(self.gen, &a.expr), v),
            None => String::new(),
        }
    }
    /// Dynamic label (0.31.0): label may be a String expression
    /// over state; returns (initial Kotlin expr, is_dynamic).
    pub(crate) fn label_expr(&self, node: &UiNode) -> (String, bool) {
        match node.args.iter().find(|a| a.name.as_deref() == Some("label")).map(|a| &a.expr) {
            Some(Expr::Str(s)) => (format!("\"{}\"", c_escape(s)), false),
            Some(e) => (format!("{}.toString()", kotlin_expr(self.gen, e)), true),
            None => ("\"Button\"".into(), false),
        }
    }
    /// Font role (0.30.0 F3): apply the declared per-role axes/
    /// weight/features/tabular/opsz to a TextView/Button/Switch.
    pub(crate) fn apply_font(&self, node: &UiNode, v: &str, out: &mut String, indent: &str) {
        if let Some(role) = self.arg_str(node, "font") {
            let _ = writeln!(out, "{}LaghuFonts.apply({}, \"{}\")", indent, v, c_escape(&role));
        }
    }
    /// Literal colour -> Kotlin Int expression (named palette or hex).
    pub(crate) fn color_kotlin(&self, value: &str) -> String {
        let hex = match value {
            "navy" => "0A192F", "teal" => "008080", "green" => "50DC78",
            "darkgreen" => "3CA05A", "amber" => "F0C83C", "red" => "DC5050",
            "blue" => "508CF0", "purple" => "9664DC", "white" => "FFFFFF",
            "black" => "000000", "gray" | "grey" => "8C8C8C",
            "orange" => "F08C3C", "pink" => "F078B4", "cyan" => "50DCDC",
            other => other.strip_prefix('#').unwrap_or("008080"),
        };
        if hex.len() == 8 { format!("0x{}.toInt()", hex.to_uppercase()) }
        else { format!("0xFF{}.toInt()", hex.to_uppercase()) }
    }
    /// Phase 4.4: live region / custom action / focus order applied to
    /// any generated view; counters feed the Lab imeA11y verdict.
    pub(crate) fn apply_a11y(&self, node: &UiNode, v: &str, out: &mut String, indent: &str) {
        if let Some(lr) = self.arg_str(node, "liveRegion") {
            let mode = match lr.as_str() { "assertive" => 2, "polite" => 1, _ => 0 };
            let _ = writeln!(out, "{}{}.accessibilityLiveRegion = {}; liveRegions++", indent, v, mode);
        }
        if let Some(label) = self.arg_str(node, "customAction") {
            let _ = writeln!(out, "{}{}.accessibilityDelegate = object : View.AccessibilityDelegate() {{", indent, v);
            let _ = writeln!(out, "{}    override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {{ super.onInitializeAccessibilityNodeInfo(host, info); info.addAction(AccessibilityNodeInfo.AccessibilityAction(0x10000001, \"{}\")) }}", indent, c_escape(&label));
            let _ = writeln!(out, "{}    override fun performAccessibilityAction(host: View, action: Int, args: Bundle?): Boolean {{ if (action == 0x10000001) {{ host.performClick(); return true }}; return super.performAccessibilityAction(host, action, args) }}", indent);
            let _ = writeln!(out, "{}}}; customActions++", indent);
        }
        if let Some(order) = node.args.iter().find(|a| a.name.as_deref() == Some("focusOrder"))
            .and_then(|a| match &a.expr { Expr::Int(n) => Some(*n), _ => None }) {
            let _ = writeln!(out, "{}{}.id = {}; {}.nextFocusForwardId = {}; {}.isFocusable = true; focusOrderNodes++",
                indent, v, 10000 + order, v, 10001 + order, v);
        }
    }
    pub(crate) fn ui(&mut self, nodes: &[UiNode], parent: &str, out: &mut String, indent: &str) {
        for node in nodes {
            let v = self.fresh();
            let arg = |n: &str| node.args.iter().find(|a| a.name.as_deref() == Some(n));
            match node.kind.as_str() {
                "column" | "row" => {
                    let orient = if node.kind == "column" { "VERTICAL" } else { "HORIZONTAL" };
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.{} }}", indent, v, orient);
                    self.apply_no_clip(&v, out, indent);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_gap(node, &v, node.kind == "column", 0.0, out, indent);
                    self.apply_style(node, &v, out, indent, false);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                    self.parent_stack.push(node.kind.clone());
                    self.ui(&node.children, &v, out, indent);
                    self.parent_stack.pop();
                }
                "flow" => {
                    // Wrapping flow (0.31.0 generic update): chips
                    // and other compact controls wrap with real
                    // horizontal/vertical gaps instead of touching
                    // or clipping each other's shadows.
                    let _ = writeln!(out, "{}val {} = LaghuFlowLayout(this)", indent, v);
                    if let Some(label) = self.arg_str(node, "label") {
                        let _ = writeln!(out, "{}{}.contentDescription = \"{}\"", indent, v, c_escape(&label));
                    }
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    let gap_x = self.num_expr_first(node, &["columnGap", "gap"], 8.0);
                    let gap_y = self.num_expr_first(node, &["rowGap", "gap"], 8.0);
                    let stmt = format!("{}.setGaps(LaghuMaterial.dp({}, {}), LaghuMaterial.dp({}, {}))", v, v, gap_x, v, gap_y);
                    let _ = writeln!(out, "{}{}", indent, stmt);
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                    self.parent_stack.push(node.kind.clone());
                    self.ui(&node.children, &v, out, indent);
                    self.parent_stack.pop();
                }
                "text" => {
                    let expr = node.args.first().map(|a| kotlin_expr(self.gen, &a.expr)).unwrap_or_else(|| "\"\"".into());
                    let size = match arg("size").map(|a| &a.expr) {
                        Some(Expr::Int(n)) => *n as f64,
                        Some(Expr::Float(f)) => *f,
                        _ => 20.0,
                    };
                    if self.gen.theme.as_deref() == Some("material") {
                        // Material preset: body type scale (16sp
                        // default), on-surface colour, 16dp inset.
                        let msize = if arg("size").is_some() { size } else { 16.0 };
                        let _ = writeln!(out, "{}val {} = TextView(this).apply {{ text = {}.toString(); textSize = {}f; setTextColor(0xFF1C1B1F.toInt()); setBackgroundColor(0xFFFFFBFE.toInt()); setPadding(dp(16), dp(8), dp(16), dp(8)) }}", indent, v, expr, msize);
                    } else {
                        let _ = writeln!(out, "{}val {} = TextView(this).apply {{ text = {}.toString(); textSize = {}f; setPadding(16, 8, 16, 8) }}", indent, v, expr, size);
                    }
                    self.apply_font(node, &v, out, indent);
                    self.apply_style(node, &v, out, indent, true);
                    self.apply_padding(node, &v, (16.0, 8.0, 16.0, 8.0), out, indent);
                    if self.has_arg(node, "size") {
                        let size_expr = self.num_expr(node, "size", size);
                        let _ = writeln!(out, "{}{}.textSize = {}", indent, v, size_expr);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.textSize = {} }}", indent, v, size_expr);
                    }
                    if matches!(node.args.iter().find(|a| a.name.as_deref() == Some("bold")).map(|a| &a.expr), Some(Expr::Bool(true))) {
                        let _ = writeln!(out, "{}{}.setTypeface({}.typeface, android.graphics.Typeface.BOLD)", indent, v, v);
                    }
                    // Measured text (0.30.0 F2): ellipsize/maxLines on
                    // the retained TextView; the platform measures
                    // against the real view width at the user's font
                    // scale (TextView textSize is sp).
                    if let Some(ml) = arg("maxLines").and_then(|a| match &a.expr { Expr::Int(n) => Some(*n), _ => None }) {
                        let _ = writeln!(out, "{}{}.maxLines = {}; {}.isSingleLine = {}", indent, v, ml, v, ml == 1);
                    }
                    if let Some(e) = self.arg_str(node, "ellipsize") {
                        let mode = match e.as_str() {
                            "middle" => "android.text.TextUtils.TruncateAt.MIDDLE",
                            "start" => "android.text.TextUtils.TruncateAt.START",
                            "none" => "null",
                            _ => "android.text.TextUtils.TruncateAt.END",
                        };
                        let _ = writeln!(out, "{}{}.ellipsize = {}", indent, v, mode);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                    // Retained diff (0.7.0): updater touches this view
                    // only when its bound value actually changed.
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = {}.toString(); if ({}.text.toString() != nv) {{ {}.text = nv; {}.invalidate(); viewUpdates++ }} }}",
                        indent, expr, v, v, v);
                }
                "button" => {
                    let (label_expr, label_dynamic) = self.label_expr(node);
                    let idx = self.event_idx; self.event_idx += 1;
                    let _ = writeln!(out, "{}val {} = Button(this).apply {{ text = {}; contentDescription = {}; minHeight = dp(48); isFocusable = true; isFocusableInTouchMode = false; isAllCaps = false; setOnFocusChangeListener {{ _, f -> alpha = if (f) 0.75f else 1f; scaleX = if (f) 1.02f else 1f; scaleY = if (f) 1.02f else 1f }} }}",
                        indent, v, label_expr, label_expr);
                    if label_dynamic {
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = {}; if ({}.text.toString() != nv) {{ {}.text = nv; {}.contentDescription = nv; viewUpdates++ }} }}",
                            indent, label_expr, v, v, v);
                    }
                    if self.gen.theme.as_deref() == Some("material") {
                        // Material preset: filled button, primary
                        // container, fully rounded shape, label type.
                        let _ = writeln!(out, "{}{}.apply {{ background = android.graphics.drawable.GradientDrawable().apply {{ setColor(0xFF6750A4.toInt()); cornerRadius = dp(20).toFloat() }}; setTextColor(0xFFFFFFFF.toInt()); textSize = 14f; letterSpacing = 0.01f; isAllCaps = false; stateListAnimator = null; elevation = dp(1).toFloat(); setPadding(dp(24), dp(10), dp(24), dp(10)) }}", indent, v);
                    }
                    self.apply_font(node, &v, out, indent);
                    self.apply_style(node, &v, out, indent, true);
                    self.apply_padding(node, &v, (16.0, 8.0, 16.0, 8.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    let hap = self.haptic_stmt(node, &v);
                    let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeEvent{}(); afterEvent() }}", indent, v, hap, idx);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "switch" => {
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Switch".into(),
                    };
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let idx = self.event_idx; self.event_idx += 1;
                    let _ = writeln!(out, "{}val {} = android.widget.Switch(this).apply {{ text = \"{}\"; contentDescription = \"{}\"; minHeight = dp(48); isFocusable = true; setPadding(dp(16), dp(8), dp(16), dp(8)) }}",
                        indent, v, c_escape(&label), c_escape(&label));
                    if let Some(field) = &bind_field {
                        let cap = cap_first(field);
                        let _ = writeln!(out, "{}{}.isChecked = nativeGet{}()", indent, v, cap);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = nativeGet{}(); if ({}.isChecked != nv) {{ {}.isChecked = nv; viewUpdates++ }} }}",
                            indent, cap, v, v);
                    }
                    self.apply_font(node, &v, out, indent);
                    self.apply_style(node, &v, out, indent, true);
                    self.apply_switch_colors(node, &v, out, indent);
                    self.apply_padding(node, &v, (16.0, 8.0, 16.0, 8.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    let hap = self.haptic_stmt(node, &v);
                    let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeEvent{}(); afterEvent() }}", indent, v, hap, idx);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "slider" => {
                    // Slider (seam 0.1): SeekBar 0..1000 bound to an
                    // F64 state field. Dragging writes through
                    // nativeSet<Field> and refreshes (live picture
                    // parameters); persist on stop-tracking. The
                    // updater syncs from state only when not dragging.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Slider".into(),
                    };
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let num_arg = |n: &str, d: f64| match arg(n).map(|a| &a.expr) {
                        Some(Expr::Float(f)) => *f,
                        Some(Expr::Int(i)) => *i as f64,
                        _ => d,
                    };
                    let (mn, mx) = (num_arg("min", 0.0), num_arg("max", 1.0));
                    let (mn, mx) = if mx > mn { (mn, mx) } else { (mn, mn + 1.0) };
                    let tv = self.fresh();
                    let sv = self.fresh();
                    let dv = self.fresh();
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.VERTICAL }}", indent, v);
                    let _ = writeln!(out, "{}val {} = TextView(this).apply {{ text = \"{}\"; textSize = 14f; setPadding(dp(16), dp(8), dp(16), 0) }}",
                        indent, tv, c_escape(&label));
                    let _ = writeln!(out, "{}{}.addView({})", indent, v, tv);
                    let _ = writeln!(out, "{}val {} = android.widget.SeekBar(this).apply {{ max = 1000; contentDescription = \"{}\"; minHeight = dp(48); isFocusable = true; setPadding(dp(16), dp(8), dp(16), dp(8)) }}",
                        indent, sv, c_escape(&label));
                    let _ = writeln!(out, "{}{}.addView({})", indent, v, sv);
                    let _ = writeln!(out, "{}var {} = false", indent, dv);
                    self.apply_no_clip(&v, out, indent);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_gap(node, &v, true, 0.0, out, indent);
                    self.apply_style(node, &v, out, indent, false);
                    if let Some(c) = self.color_expr(node, "color") {
                        let _ = writeln!(out, "{}{}.setTextColor({})", indent, tv, c);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setTextColor({}) }}", indent, tv, c);
                    }
                    self.apply_a11y(node, &sv, out, indent);
                    if let Some(field) = &bind_field {
                        let cap = cap_first(field);
                        let _ = writeln!(out, "{}{}.progress = (((nativeGet{}() - ({})) / ({})) * 1000.0).toInt().coerceIn(0, 1000)",
                            indent, sv, cap, mn, mx - mn);
                        let _ = writeln!(out, "{}{}.setOnSeekBarChangeListener(object : android.widget.SeekBar.OnSeekBarChangeListener {{", indent, sv);
                        let _ = writeln!(out, "{}    override fun onProgressChanged(sb: android.widget.SeekBar?, progress: Int, fromUser: Boolean) {{ if (fromUser) {{ nativeSet{}(({} ) + ({}) * progress / 1000.0); refresh() }} }}",
                            indent, cap, mn, mx - mn);
                        let _ = writeln!(out, "{}    override fun onStartTrackingTouch(sb: android.widget.SeekBar?) {{ {} = true }}", indent, dv);
                        let _ = writeln!(out, "{}    override fun onStopTrackingTouch(sb: android.widget.SeekBar?) {{ {} = false; persist() }}", indent, dv);
                        let _ = writeln!(out, "{}}})", indent);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; if (!{}) {{ val np = (((nativeGet{}() - ({})) / ({})) * 1000.0).toInt().coerceIn(0, 1000); if ({}.progress != np) {{ {}.progress = np; viewUpdates++ }} }} }}",
                            indent, dv, cap, mn, mx - mn, sv, sv);
                    }
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "segmented" => {
                    // Segmented control (0.31.0): pipe-separated
                    // options bound to an Int state field. The host
                    // writes the bind, then the handler runs (the
                    // switch contract). Selected styling comes from
                    // selectedColor/selectedBackground token
                    // expressions, reapplied by the retained updater.
                    let label = self.arg_str(node, "label").unwrap_or_else(|| "Segmented".into());
                    let options: Vec<String> = self.arg_str(node, "options").unwrap_or_default()
                        .split('|').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect();
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()), _ => None,
                    };
                    let idx = self.event_idx; self.event_idx += 1;
                    let ov = self.fresh();
                    let odv = self.fresh();
                    let sel_bg = self.color_expr(node, "selectedBackground")
                        .unwrap_or_else(|| "0xFF22356E.toInt()".into());
                    let sel_fg = self.color_expr(node, "selectedColor")
                        .unwrap_or_else(|| "0xFFFFFFFF.toInt()".into());
                    // Unselected options are transparent over the
                    // track (background token on the container).
                    let bg = "0x00000000".to_string();
                    let fg = self.color_expr(node, "color")
                        .unwrap_or_else(|| "0xFF1C2438.toInt()".into());
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.HORIZONTAL; contentDescription = \"{}\"; setPadding(dp(4), dp(4), dp(4), dp(4)) }}",
                        indent, v, c_escape(&label));
                    self.apply_no_clip(&v, out, indent);
                    self.apply_padding(node, &v, (4.0, 4.0, 4.0, 4.0), out, indent);
                    self.apply_gap(node, &v, false, 4.0, out, indent);
                    // Track material: background/radius/elevation/
                    // shadow/top-edge tokens on the container.
                    self.apply_style(node, &v, out, indent, false);
                    let _ = writeln!(out, "{}val {} = mutableListOf<Button>(); val {} = mutableListOf<LaghuMaterialDrawable>()", indent, ov, odv);
                    let hap = self.haptic_stmt(node, &v);
                    for (i, opt) in options.iter().enumerate() {
                        let bv = self.fresh();
                        let _ = writeln!(out, "{}val {} = Button(this).apply {{ text = \"{}\"; contentDescription = \"{}\"; minHeight = dp(48); isAllCaps = false; isFocusable = true }}",
                            indent, bv, c_escape(opt), c_escape(opt));
                        self.apply_font(node, &bv, out, indent);
                        if let Some(field) = &bind_field {
                            let cap = cap_first(field);
                            let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeSet{}({}L); nativeEvent{}(); afterEvent() }}",
                                indent, bv, hap, cap, i, idx);
                        }
                        let dv = self.fresh();
                        let _ = writeln!(out, "{}val {} = LaghuMaterialDrawable(); {}.add({})", indent, dv, odv, dv);
                        let _ = writeln!(out, "{}{}.add({}); {}.addView({}, LinearLayout.LayoutParams(0, -2, 1f))",
                            indent, ov, bv, v, bv);
                    }
                    if let Some(field) = &bind_field {
                        let cap = cap_first(field);
                        let surface = format!("if (on) {} else {}", sel_bg, bg);
                        let base_elevation = self.num_expr(node, "elevation", 0.0);
                        let elevation_expr = if self.has_arg(node, "selectedElevation") {
                            format!("if (on) {} else {}", self.num_expr(node, "selectedElevation", 0.0), base_elevation)
                        } else { base_elevation };
                        let call = self.material_call_elevation(node, "b", "d", &surface, 12.0, &elevation_expr);
                        let paint = format!("val sel = nativeGet{}().toInt(); for ((i, b) in {}.withIndex()) {{ val on = i == sel; val d = {}[i]; b.isSelected = on; {}; b.setTextColor(if (on) {} else {}) }}",
                            cap, ov, odv, call, sel_fg, fg);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, paint);
                        let _ = writeln!(out, "run {{ {} }}", paint);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "chip" => {
                    // Chip (0.31.0): a toggle-shaped button. Selected
                    // state is a Bool expression over state (the app
                    // owns the truth); the handler runs on tap.
                    let (label_expr, label_dynamic) = self.label_expr(node);
                    let idx = self.event_idx; self.event_idx += 1;
                    let sel_expr = arg("selected").map(|a| kotlin_expr(self.gen, &a.expr))
                        .unwrap_or_else(|| "false".into());
                    let sel_bg = self.color_expr(node, "selectedBackground")
                        .unwrap_or_else(|| "0xFF22356E.toInt()".into());
                    let sel_fg = self.color_expr(node, "selectedColor")
                        .unwrap_or_else(|| "0xFFFFFFFF.toInt()".into());
                    let bg = self.color_expr(node, "background").or_else(|| self.color_expr(node, "bg"))
                        .unwrap_or_else(|| "0x00000000".into());
                    let fg = self.color_expr(node, "color")
                        .unwrap_or_else(|| "0xFF1C2438.toInt()".into());
                    let _ = writeln!(out, "{}val {} = Button(this).apply {{ text = {}; contentDescription = {}; minHeight = dp(48); isAllCaps = false; isFocusable = true; setPadding(dp(16), dp(8), dp(16), dp(8)) }}",
                        indent, v, label_expr, label_expr);
                    self.apply_font(node, &v, out, indent);
                    let drawable = self.fresh();
                    let _ = writeln!(out, "{}val {} = LaghuMaterialDrawable()", indent, drawable);
                    let surface = format!("if (on) {} else {}", sel_bg, bg);
                    // elevation is the base lift; selectedElevation
                    // overrides it for the selected chip only, and
                    // goes through material apply so the shadow
                    // outline and top edge follow the lift.
                    let base_elevation = self.num_expr(node, "elevation", 0.0);
                    let elevation_expr = if self.has_arg(node, "selectedElevation") {
                        format!("if (on) {} else {}", self.num_expr(node, "selectedElevation", 0.0), base_elevation)
                    } else { base_elevation };
                    let call = self.material_call_elevation(node, &v, &drawable, &surface, 24.0, &elevation_expr);
                    let paint = format!("val on = {}; {}.isSelected = on; {}; {}.setTextColor(if (on) {} else {})",
                        sel_expr, v, call, v, sel_fg, fg);
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}; {} }}", indent, paint,
                        if label_dynamic { format!("val nv = {}; if ({}.text.toString() != nv) {{ {}.text = nv; {}.contentDescription = nv }}", label_expr, v, v, v) } else { String::new() });
                    let _ = writeln!(out, "run {{ {} }}", paint);
                    self.apply_padding(node, &v, (16.0, 8.0, 16.0, 8.0), out, indent);
                    // visible/hideWhenEmpty without colour fight.
                    if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("visible")) {
                        let e = kotlin_expr(self.gen, &a.expr);
                        let _ = writeln!(out, "{}{}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE", indent, v, e);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE }}", indent, v, e);
                    }
                    if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("hideWhenEmpty")) {
                        let e = kotlin_expr(self.gen, &a.expr);
                        let _ = writeln!(out, "{}{}.visibility = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE", indent, v, e);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.visibility = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE }}", indent, v, e);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    let hap = self.haptic_stmt(node, &v);
                    let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeEvent{}(); afterEvent() }}", indent, v, hap, idx);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "stepper" => {
                    // Stepper (0.31.0): minus/value/plus bound to an
                    // Int state field, clamped to min..max by the
                    // host before the handler runs.
                    let label = self.arg_str(node, "label").unwrap_or_else(|| "Quantity".into());
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()), _ => None,
                    };
                    let mn = self.arg_int(node, "min").unwrap_or(0);
                    let mx = self.arg_int(node, "max").unwrap_or(999);
                    let step = self.arg_int(node, "step").unwrap_or(1).max(1);
                    let idx = self.event_idx; self.event_idx += 1;
                    let mv = self.fresh(); let tv = self.fresh(); let pv = self.fresh();
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.HORIZONTAL; contentDescription = \"{}\" }}",
                        indent, v, c_escape(&label));
                    let _ = writeln!(out, "{}val {} = Button(this).apply {{ text = \"\\u2212\"; contentDescription = \"Decrease {}\"; minHeight = dp(48); minWidth = dp(56); isAllCaps = false }}",
                        indent, mv, c_escape(&label));
                    let _ = writeln!(out, "{}val {} = TextView(this).apply {{ textSize = 18f; gravity = android.view.Gravity.CENTER; setPadding(dp(16), dp(8), dp(16), dp(8)); contentDescription = \"{}\" }}",
                        indent, tv, c_escape(&label));
                    let _ = writeln!(out, "{}val {} = Button(this).apply {{ text = \"+\"; contentDescription = \"Increase {}\"; minHeight = dp(48); minWidth = dp(56); isAllCaps = false }}",
                        indent, pv, c_escape(&label));
                    self.apply_font(node, &tv, out, indent);
                    self.apply_no_clip(&v, out, indent);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_gap(node, &v, false, 8.0, out, indent);
                    // Token colours: color = value ink,
                    // background = button fill, selectedColor =
                    // button ink. Material tokens shape the buttons.
                    if let Some(c) = self.color_expr(node, "color") {
                        let _ = writeln!(out, "{}{}.setTextColor({})", indent, tv, c);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setTextColor({}) }}", indent, tv, c);
                    }
                    {
                        let surface = self.color_expr(node, "background")
                            .or_else(|| self.color_expr(node, "bg"))
                            .unwrap_or_else(|| "0".into());
                        for b in [&mv, &pv] {
                            self.apply_material_surface(node, b, &surface, 12.0, 0.0, out, indent);
                        }
                    }
                    if let Some(c) = self.color_expr(node, "selectedColor") {
                        for b in [&mv, &pv] {
                            let _ = writeln!(out, "{}{}.setTextColor({})", indent, b, c);
                            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setTextColor({}) }}", indent, b, c);
                        }
                    }
                    let hap = self.haptic_stmt(node, &v);
                    if let Some(field) = &bind_field {
                        let cap = cap_first(field);
                        let _ = writeln!(out, "{}{}.text = nativeGet{}().toString()", indent, tv, cap);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val nv = nativeGet{}().toString(); if ({}.text.toString() != nv) {{ {}.text = nv; viewUpdates++ }} }}",
                            indent, cap, tv, tv);
                        let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeSet{}((nativeGet{}() - {}L).coerceIn({}L, {}L)); nativeEvent{}(); afterEvent() }}",
                            indent, mv, hap, cap, cap, step, mn, mx, idx);
                        let _ = writeln!(out, "{}{}.setOnClickListener {{ {}nativeSet{}((nativeGet{}() + {}L).coerceIn({}L, {}L)); nativeEvent{}(); afterEvent() }}",
                            indent, pv, hap, cap, cap, step, mn, mx, idx);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({}); {}.addView({}); {}.addView({})", indent, v, mv, v, tv, v, pv);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "progress" => {
                    // Progress (0.31.0): bar (default) or ring.
                    // value/max are Int expressions over state;
                    // color = fill, background = track. The label
                    // is the accessibility contract; the app shows
                    // the same numbers as text beside it.
                    let label = self.arg_str(node, "label").unwrap_or_else(|| "Progress".into());
                    let value_expr = arg("value").map(|a| kotlin_expr(self.gen, &a.expr))
                        .unwrap_or_else(|| "0L".into());
                    let max_expr = arg("max").map(|a| kotlin_expr(self.gen, &a.expr))
                        .unwrap_or_else(|| "1L".into());
                    let fill = self.color_expr(node, "color")
                        .unwrap_or_else(|| "0xFFE9B44C.toInt()".into());
                    let track = self.color_expr(node, "background").or_else(|| self.color_expr(node, "bg"))
                        .unwrap_or_else(|| "0xFFD8C3A5.toInt()".into());
                    let style = self.arg_str(node, "style").unwrap_or_else(|| "bar".into());
                    if style == "ring" {
                        let size_expr = self.num_expr(node, "height", 72.0);
                        let fv = self.fresh(); let tv2 = self.fresh(); let bv2 = self.fresh();
                        let _ = writeln!(out, "{}var {} = 0f; var {} = {}; var {} = {}",
                            indent, fv, tv2, track, bv2, fill);
                        let _ = writeln!(out, "{}val {} = object : View(this) {{ override fun onDraw(canvas: android.graphics.Canvas) {{ super.onDraw(canvas); val p = android.graphics.Paint().apply {{ isAntiAlias = true; style = android.graphics.Paint.Style.STROKE; strokeWidth = dp(8).toFloat(); strokeCap = android.graphics.Paint.Cap.ROUND }}; val r = android.graphics.RectF(dp(6).toFloat(), dp(6).toFloat(), width - dp(6).toFloat(), height - dp(6).toFloat()); p.color = {}; canvas.drawArc(r, -90f, 360f, false, p); p.color = {}; canvas.drawArc(r, -90f, 360f * {}, false, p) }} }}.apply {{ contentDescription = \"{}\" }}",
                            indent, v, tv2, bv2, fv, c_escape(&label));
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val mx = ({}).toFloat().coerceAtLeast(1f); {} = (({}).toFloat() / mx).coerceIn(0f, 1f); {} = {}; {} = {}; {}.invalidate() }}",
                            indent, max_expr, fv, value_expr, tv2, track, bv2, fill, v);
                        let _ = writeln!(out, "run {{ val mx = ({}).toFloat().coerceAtLeast(1f); {} = (({}).toFloat() / mx).coerceIn(0f, 1f) }}",
                            max_expr, fv, value_expr);
                        self.apply_material_surface(node, &v, "0", 36.0, 0.0, out, indent);
                        self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                        self.apply_a11y(node, &v, out, indent);
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(LaghuMaterial.dp({}, {}), LaghuMaterial.dp({}, {})))",
                            indent, parent, v, v, size_expr, v, size_expr);
                        self.apply_child_layout(node, &v, out, indent);
                    } else {
                        let height_expr = self.num_expr(node, "height", 10.0);
                        let fv = self.fresh(); let sv = self.fresh();
                        let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.HORIZONTAL; contentDescription = \"{}\" }}",
                            indent, v, c_escape(&label));
                        self.apply_no_clip(&v, out, indent);
                        self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                        // Track is the container material; fill is
                        // its own material surface over it.
                        self.apply_material_surface(node, &v, &track, 5.0, 0.0, out, indent);
                        let _ = writeln!(out, "{}val {} = View(this)", indent, fv);
                        let _ = writeln!(out, "{}val {} = View(this)", indent, sv);
                        self.apply_material_surface(node, &fv, &fill, 5.0, 0.0, out, indent);
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(0, LaghuMaterial.dp({}, {}), 0f)); {}.addView({}, LinearLayout.LayoutParams(0, LaghuMaterial.dp({}, {}), 1f))",
                            indent, v, fv, fv, height_expr, v, sv, sv, height_expr);
                        let weights = format!("val mx = ({}).toFloat().coerceAtLeast(1f); val frac = (({}).toFloat() / mx).coerceIn(0f, 1f); ({}.layoutParams as LinearLayout.LayoutParams).weight = frac; ({}.layoutParams as LinearLayout.LayoutParams).weight = 1f - frac; ({}.layoutParams as LinearLayout.LayoutParams).height = LaghuMaterial.dp({}, {}); ({}.layoutParams as LinearLayout.LayoutParams).height = LaghuMaterial.dp({}, {})",
                            max_expr, value_expr, fv, sv, fv, fv, height_expr, sv, sv, height_expr);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}; {}.requestLayout() }}", indent, weights, v);
                        let _ = writeln!(out, "run {{ {} }}", weights);
                        self.apply_a11y(node, &v, out, indent);
                        let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                        self.apply_child_layout(node, &v, out, indent);
                    }
                }
                "pad" => {
                    // Pointer pad (seam 0.4): batched multi-touch
                    // samples into the bound String field, handler
                    // runs, field cleared before any persist —
                    // transient pointer state is never persisted.
                    // No afterEvent() per motion batch: pad
                    // batches must not write the state file per
                    // motion event. But a gesture END (ended=1 /
                    // cancelled=1) is one ordinary event: drain
                    // facade requests the handler queued (e.g. a
                    // swipe-surf media load) and persist derived
                    // state once, or the gesture's effect waits
                    // for an unrelated button (Channel 3L 1.2a).
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Pad".into(),
                    };
                    let height = match arg("height").map(|a| &a.expr) {
                        Some(Expr::Int(n)) => *n,
                        _ => 180,
                    };
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let overlay = matches!(arg("overlay").map(|a| &a.expr), Some(Expr::Bool(true)));
                    let idx = self.event_idx; self.event_idx += 1;
                    match &bind_field {
                        Some(field) => {
                            let cap = cap_first(field);
                            // Pad typed event (0.30.2): declared
                            // event padInput: PadEvent also emits
                            // typed fields parsed from the batch
                            // header; string bind stays for compat.
                            let pad_typed = self.gen.events.iter()
                                .find(|(n, _, _)| n == "padInput")
                                .and_then(|(_, ty, _)| self.gen.record_fields(&ty.name).cloned())
                                .map(|rfs| {
                                    let args: Vec<String> = rfs.iter().map(|f| {
                                        if f.ty.name == "String" { "batch".to_string() }
                                        else if f.ty.name == "Bool" { format!("batch.contains(\"{}=1\")", f.name) }
                                        else { format!("(batch.substringAfter(\"{}=\", \"0\").substringBefore(\" \").toLongOrNull() ?: 0L)", f.name) }
                                    }).collect();
                                    format!(" LaghuEvents.emitPadInput({});", args.join(", "))
                                }).unwrap_or_default();
                            let _ = writeln!(out, "{}val {} = LaghuPadView(this, \"{}\", {}) {{ batch -> nativeSet{}(batch); nativeEvent{}(); nativeSet{}(\"\");{} if (batch.contains(\"ended=1\") || batch.contains(\"cancelled=1\")) afterEvent() else refresh() }}",
                                indent, v, c_escape(&label), overlay, cap, idx, cap, pad_typed);
                        }
                        None => {
                            let _ = writeln!(out, "{}val {} = LaghuPadView(this, \"{}\", {}) {{ batch -> nativeEvent{}(); if (batch.contains(\"ended=1\") || batch.contains(\"cancelled=1\")) afterEvent() else refresh() }}",
                                indent, v, c_escape(&label), overlay, idx);
                        }
                    }
                    self.apply_a11y(node, &v, out, indent);
                    if overlay {
                        // Overlay pad (1.2b): transparent, pulled up
                        // over the preceding canvas by its own height
                        // so gestures land on the tube itself.
                        if self.canvas_idx > 0 {
                            let ci = self.canvas_idx - 1;
                            let _ = writeln!(out, "{}val {}Lp = LinearLayout.LayoutParams(-1, dp(canvasHdp{})); {}Lp.topMargin = -dp(canvasHdp{}); {}.elevation = dp(4).toFloat(); {}.addView({}, {}Lp)", indent, v, ci, v, ci, v, parent, v, v);
                        } else {
                            let _ = writeln!(out, "{}val {}Lp = LinearLayout.LayoutParams(-1, dp({})); {}Lp.topMargin = -dp({}); {}.elevation = dp(4).toFloat(); {}.addView({}, {}Lp)", indent, v, height, v, height, v, parent, v, v);
                        }
                    } else {
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, dp({})))", indent, parent, v, height);
                    }
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                }
                "hostui" => {
                    // Host UI overlay (Channel 3L hybrid, Robert
                    // 2026-12-21): app glue provides a custom
                    // Canvas view (package.HostUiView) drawn over
                    // the preceding canvas; it sends command
                    // batches into the bound String field exactly
                    // like pad, Laghu owns all policy/state.
                    // Absent glue = labelled plain view, no crash.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Host UI".into(),
                    };
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let idx = self.event_idx; self.event_idx += 1;
                    let cap = bind_field.as_deref().map(cap_first).unwrap_or_default();
                    let _ = writeln!(out, "{}val {}: View = try {{ Class.forName(packageName + \".HostUiView\").getConstructor(Context::class.java, String::class.java, Function1::class.java).newInstance(this, \"{}\", {{ batch: String -> nativeSet{}(batch); nativeEvent{}(); nativeSet{}(\"\"); afterEvent() }}) as View }} catch (e: Throwable) {{ android.util.Log.w(\"LaghuHostUi\", \"HostUiView absent: \" + e); View(this).apply {{ contentDescription = \"{}\" }} }}",
                        indent, v, c_escape(&label), cap, idx, cap, c_escape(&label));
                    self.apply_a11y(node, &v, out, indent);
                    if self.canvas_idx > 0 {
                        let ci = self.canvas_idx - 1;
                        let _ = writeln!(out, "{}val {}Lp = LinearLayout.LayoutParams(-1, dp(canvasHdp{})); {}Lp.topMargin = -dp(canvasHdp{}); {}.elevation = dp(8).toFloat(); {}.addView({}, {}Lp)", indent, v, ci, v, ci, v, parent, v, v);
                    } else {
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, dp(203)))", indent, parent, v);
                    }
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                }
                "textfield" => {
                    let hint = match arg("hint").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Input".into(),
                    };
                    let bind_field = match arg("bind").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let ev = self.fresh();
                    let container_v = v.clone();
                    // Event index allocated in traversal order
                    // whether or not a bind is present (buttons()
                    // counts every textfield with a handler).
                    let change_idx = if node.handler.is_empty() { None } else { let i = self.event_idx; self.event_idx += 1; Some(i) };
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.VERTICAL }}", indent, v);
                    self.apply_no_clip(&v, out, indent);
                    self.apply_gap(node, &v, true, 4.0, out, indent);
                    let _ = writeln!(out, "{}val {} = EditText(this).apply {{ hint = \"{}\"; contentDescription = \"{}\"; minHeight = dp(48); isFocusable = true; setPadding(dp(16), dp(12), dp(16), dp(12)) }}",
                        indent, ev, c_escape(&hint), c_escape(&hint));
                    let _ = writeln!(out, "{}{}.addView({})", indent, v, ev);
                    self.apply_font(node, &ev, out, indent);
                    self.apply_padding(node, &ev, (16.0, 12.0, 16.0, 12.0), out, indent);
                    // Token style on the field itself.
                    if let Some(c) = self.color_expr(node, "color") {
                        let _ = writeln!(out, "{}{}.setTextColor({})", indent, ev, c);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setTextColor({}) }}", indent, ev, c);
                    }
                    if let Some(c) = self.color_expr(node, "hintColor") {
                        let _ = writeln!(out, "{}{}.setHintTextColor({})", indent, ev, c);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.setHintTextColor({}) }}", indent, ev, c);
                    }
                    {
                        let surface = self.color_expr(node, "background")
                            .or_else(|| self.color_expr(node, "bg"));
                        if surface.is_some() || self.has_material_args(node) {
                            self.apply_material_surface(node, &ev,
                                surface.as_deref().unwrap_or("0"), 12.0, 0.0, out, indent);
                        }
                    }
                    if let Some(err_arg) = node.args.iter().find(|a| a.name.as_deref() == Some("error")) {
                        let err_expr = format!("{}.toString()", kotlin_expr(self.gen, &err_arg.expr));
                        let err_color = self.color_expr(node, "errorColor")
                            .unwrap_or_else(|| "0xFFB3261E.toInt()".into());
                        let rv = self.fresh();
                        let _ = writeln!(out, "{}val {} = TextView(this).apply {{ textSize = 14f; setPadding(dp(16), dp(4), dp(16), dp(4)); accessibilityLiveRegion = 1 }}",
                            indent, rv);
                        let _ = writeln!(out, "{}{}.addView({})", indent, v, rv);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val e = {}; if ({}.text.toString() != e) {{ {}.text = e; {}.contentDescription = e; viewUpdates++ }}; {}.visibility = if (e.isEmpty()) android.view.View.GONE else android.view.View.VISIBLE; {}.setTextColor({}) }}",
                            indent, err_expr, rv, rv, rv, rv, rv, err_color);
                        let _ = writeln!(out, "run {{ val e = {}; {}.text = e; {}.contentDescription = e; {}.visibility = if (e.isEmpty()) android.view.View.GONE else android.view.View.VISIBLE; {}.setTextColor({}) }}",
                            err_expr, rv, rv, rv, rv, err_color);
                    }
                    let v = ev;
                    if self.gen.theme.as_deref() == Some("material") {
                        // Material preset: outlined text field shape,
                        // surface fill, outline stroke, body type.
                        let _ = writeln!(out, "{}{}.apply {{ background = android.graphics.drawable.GradientDrawable().apply {{ setColor(0xFFFFFBFE.toInt()); cornerRadius = dp(4).toFloat(); setStroke(dp(1), 0xFF79747E.toInt()) }}; setTextColor(0xFF1C1B1F.toInt()); setHintTextColor(0xFF49454F.toInt()); textSize = 16f; setPadding(dp(16), dp(12), dp(16), dp(12)) }}", indent, v);
                    }
                    // Phase 4.4 IME/text depth: input type, autofill
                    // hint, IME action, composition tracking.
                    if let Some(it) = self.arg_str(node, "inputType") {
                        let code = match it.as_str() {
                            "email" => "InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_EMAIL_ADDRESS",
                            "password" => "InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_PASSWORD",
                            "number" => "InputType.TYPE_CLASS_NUMBER or InputType.TYPE_NUMBER_FLAG_DECIMAL or InputType.TYPE_NUMBER_FLAG_SIGNED",
                            "phone" => "InputType.TYPE_CLASS_PHONE",
                            "url" => "InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_VARIATION_URI",
                            "multiline" => "InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_MULTI_LINE",
                            _ => "InputType.TYPE_CLASS_TEXT",
                        };
                        let _ = writeln!(out, "{}{}.inputType = {}; imeInputTypes++", indent, v, code);
                    }
                    if let Some(af) = self.arg_str(node, "autofill") {
                        let hint_const = match af.as_str() {
                            "email" => "View.AUTOFILL_HINT_EMAIL_ADDRESS",
                            "username" => "View.AUTOFILL_HINT_USERNAME",
                            "password" => "View.AUTOFILL_HINT_PASSWORD",
                            "name" => "View.AUTOFILL_HINT_NAME",
                            "phone" => "View.AUTOFILL_HINT_PHONE",
                            "address" => "View.AUTOFILL_HINT_POSTAL_ADDRESS",
                            _ => "View.AUTOFILL_HINT_NAME",
                        };
                        if af != "none" {
                            let _ = writeln!(out, "{}if (Build.VERSION.SDK_INT >= 26) {}.setAutofillHints({}); autofillHints++", indent, v, hint_const);
                        }
                    }
                    if let Some(act) = self.arg_str(node, "imeAction") {
                        let code = match act.as_str() {
                            "search" => "EditorInfo.IME_ACTION_SEARCH",
                            "next" => "EditorInfo.IME_ACTION_NEXT",
                            "send" => "EditorInfo.IME_ACTION_SEND",
                            "go" => "EditorInfo.IME_ACTION_GO",
                            _ => "EditorInfo.IME_ACTION_DONE",
                        };
                        let _ = writeln!(out, "{}{}.imeOptions = {}; imeActions++", indent, v, code);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    if let Some(field) = bind_field {
                        let cap = cap_first(&field);
                        let _ = writeln!(out, "{}{}.setText(nativeGet{}())", indent, v, cap);
                        let _ = writeln!(out, "{}{}.addTextChangedListener(object : TextWatcher {{", indent, v);
                        if node.handler.is_empty() {
                            let _ = writeln!(out, "{}    override fun afterTextChanged(s: Editable?) {{ nativeSet{}(s?.toString() ?: \"\") }}", indent, cap);
                        } else {
                            // Change handler (0.31.0): live search /
                            // validation. Bind writes first, handler
                            // runs, host refreshes (no persist per
                            // keystroke; afterEvent on the next
                            // ordinary event persists).
                            let idx = change_idx.unwrap_or(0);
                            let _ = writeln!(out, "{}    override fun afterTextChanged(s: Editable?) {{ nativeSet{}(s?.toString() ?: \"\"); nativeEvent{}(); refresh() }}", indent, cap, idx);
                        }
                        let _ = writeln!(out, "{}    override fun beforeTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {{}}", indent);
                        let _ = writeln!(out, "{}    override fun onTextChanged(s: CharSequence?, a: Int, b: Int, c: Int) {{ if (s != null && ((s as? android.text.Spannable)?.let {{ BaseInputConnection.getComposingSpanStart(it) }} ?: -1) >= 0) imeComposingEvents++ }}", indent);
                        let _ = writeln!(out, "{}}})", indent);
                        // Retained: never clobber text/focus while typing.
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; if (!{}.hasFocus()) {{ val nv = nativeGet{}(); if ({}.text.toString() != nv) {{ {}.setText(nv); viewUpdates++ }} }} }}",
                            indent, v, cap, v, v);
                    }
                    if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("visible")) {
                        let e = kotlin_expr(self.gen, &a.expr);
                        let _ = writeln!(out, "{}{}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE", indent, container_v, e);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE }}", indent, container_v, e);
                    }
                    if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("hideWhenEmpty")) {
                        let e = kotlin_expr(self.gen, &a.expr);
                        let _ = writeln!(out, "{}{}.visibility = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE", indent, container_v, e);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.visibility = if ({}.toString().isEmpty()) android.view.View.GONE else android.view.View.VISIBLE }}", indent, container_v, e);
                    }
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, container_v);
                    self.apply_child_layout(node, &container_v, out, indent);
                }
                "imagePlaceholder" => {
                    // Labelled text slot; real image pipeline Phase 3.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Image".into(),
                    };
                    let _ = writeln!(out, "{}val {} = TextView(this).apply {{ text = \"[image: {}]\"; textSize = 14f; contentDescription = \"{}\"; setPadding(dp(16), dp(8), dp(16), dp(8)) }}",
                        indent, v, c_escape(&label), c_escape(&label));
                    self.apply_style(node, &v, out, indent, true);
                    self.apply_padding(node, &v, (16.0, 8.0, 16.0, 8.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({})", indent, parent, v);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "cover" => {
                    // Detail cover (0.20.0): async decode, placeholder
                    // until bitmap lands; reloads when URI changes.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Cover art".into(),
                    };
                    let uri_expr = node.args.iter().find(|a| a.name.is_none())
                        .map(|a| kotlin_expr(self.gen, &a.expr)).unwrap_or_else(|| "\"\"".into());
                    let _ = writeln!(out, "{}val {} = ImageView(this).apply {{ contentDescription = \"{}\" }}", indent, v, c_escape(&label));
                    let _ = writeln!(out, "{}var {}Uri = \"\"", indent, v);
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val u = {}; if (u != {}Uri) {{ {}Uri = u; if (u.isEmpty()) {{ {}.setImageBitmap(null); {}.contentDescription = \"Cover art placeholder — no adjacent image\" }} else {{ LaghuListAdapter.coverDetailLoads++; LaghuListAdapter.loadCoverAsync({}, u) }}; viewUpdates++ }} }}",
                        indent, uri_expr, v, v, v, v, v);
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    let height_expr = self.num_expr(node, "height", 240.0);
                    let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, LaghuMaterial.dp({}, {})))", indent, parent, v, v, height_expr);
                    self.apply_child_layout(node, &v, out, indent);
                }
                "list" => {
                    // Virtualized list (0.7.0): framework ListView with a
                    // recycling adapter binding one native row at a time.
                    // Row template (Phase 1.2): text(item.field) parts
                    // plus an optional imagePlaceholder slot, bound
                    // natively per row (see nativeGet<Field>Row).
                    let field = match node.args.first().map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => f.clone(),
                        _ => String::new(),
                    };
                    let cap = cap_first(&field);
                    let height_expr = self.num_expr(node, "height", 360.0);
                    let av = self.fresh();
                    let sv = self.fresh();
                    let grid = matches!(arg("grid").map(|a| &a.expr), Some(Expr::Bool(true)));
                    let select_field = match arg("select").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    // Inline row actions in this template map their
                    // relative index to this list's global
                    // nativeRowEvent<i>(position) handlers.
                    let action_count = row_template_nodes(node).iter()
                        .filter(|p| p.kind == "switch" || p.kind == "button").count();
                    let action_base = self.row_action_idx;
                    self.row_action_idx += action_count;
                    if action_count > 0 {
                        let mut arms = String::new();
                        for rel in 0..action_count {
                            arms.push_str(&format!("{} -> nativeRowEvent{}(position); ", rel, action_base + rel));
                        }
                        let _ = writeln!(out, "{}val {} = LaghuListAdapter({{ nativeGet{}Count() }}, {{ i -> nativeGet{}Row(i) }}, {{ ns, recycled -> listBinds++; listBindNs += ns; if (recycled) listRecycledBinds++ }}) {{ rel, position -> when (rel) {{ {} }}; afterEvent() }}",
                            indent, av, cap, cap, arms);
                    } else {
                        // Named onBind: a trailing lambda would bind
                        // to onRowAction (the last parameter).
                        let _ = writeln!(out, "{}val {} = LaghuListAdapter({{ nativeGet{}Count() }}, {{ i -> nativeGet{}Row(i) }}, onBind = {{ ns, recycled -> listBinds++; listBindNs += ns; if (recycled) listRecycledBinds++ }})",
                            indent, av, cap, cap);
                    }
                    if grid {
                        // Form factors (Phase 3.4): grid=true renders a
                        // GridView whose column count follows width
                        // (compact 1-2 cols, expanded 3+); same recycled
                        // adapter and row binding as the list.
                        let _ = writeln!(out, "{}val {} = GridView(this).apply {{ adapter = {}; contentDescription = \"{} grid\"; isScrollingCacheEnabled = false; cacheColorHint = 0; numColumns = when {{ resources.configuration.screenWidthDp < 600 -> 2; resources.configuration.screenWidthDp < 840 -> 3; resources.configuration.screenWidthDp < 1280 -> 4; else -> 6 }}; isFocusable = true; selector = android.graphics.drawable.ColorDrawable(__SELECTOR__); horizontalSpacing = dp(8); verticalSpacing = dp(8); isVerticalScrollBarEnabled = false; isHorizontalScrollBarEnabled = false; isScrollbarFadingEnabled = false; clipChildren = false; clipToPadding = false }}",
                            indent, v, av, c_escape(&field));
                    } else {
                        let _ = writeln!(out, "{}val {} = ListView(this).apply {{ adapter = {}; contentDescription = \"{} list\"; isScrollingCacheEnabled = false; isFastScrollEnabled = false; cacheColorHint = 0; isFocusable = true; selector = android.graphics.drawable.ColorDrawable(__SELECTOR__); isVerticalScrollBarEnabled = false; isHorizontalScrollBarEnabled = false; isScrollbarFadingEnabled = false; clipChildren = false; clipToPadding = false }}",
                            indent, v, av, c_escape(&field));
                    }
                    if let Some(sel) = &select_field {
                        let _ = writeln!(out, "{}{}.onItemSelectedListener = object : android.widget.AdapterView.OnItemSelectedListener {{ override fun onItemSelected(p: android.widget.AdapterView<*>?, view: View?, position: Int, id: Long) {{ nativeSet{}(position.toLong()); try {{ javaClass.getMethod(\"nativeOnListSelect\").invoke(this@MainActivity) }} catch (e: Exception) {{ }}; persist() }}; override fun onNothingSelected(p: android.widget.AdapterView<*>?) {{}} }}", indent, v, cap_first(sel));
                        let _ = writeln!(out, "{}{}.setOnItemClickListener {{ _, _, position, _ -> nativeSet{}(position.toLong()); try {{ javaClass.getMethod(\"nativeOnListSelect\").invoke(this) }} catch (e: Exception) {{ }}; persist(); refresh() }}",
                            indent, v, cap_first(sel));
                    }
                    let _ = writeln!(out, "{}{}.setOnTouchListener {{ view, event -> view.parent?.requestDisallowInterceptTouchEvent(true); false }}", indent, v);
                    if let Some(lbl) = self.arg_str(node, "label") {
                        let _ = writeln!(out, "{}{}.contentDescription = \"{}\"", indent, v, c_escape(&lbl));
                    }
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    // Token background/material + row gap. The
                    // divider is transparent spacing, never a
                    // visible rule unless the app paints the list
                    // background and leaves the legacy 6dp gap.
                    {
                        let surface = self.color_expr(node, "background")
                            .or_else(|| self.color_expr(node, "bg"));
                        if surface.is_some() || self.has_material_args(node) {
                            self.apply_material_surface(node, &v,
                                surface.as_deref().unwrap_or("0"), 0.0, 0.0, out, indent);
                        }
                        let divider_color = surface.clone().unwrap_or_else(|| "0".into());
                        let row_gap = self.num_expr_first(node, &["rowGap", "gap", "dividerHeight"],
                            if surface.is_some() { 6.0 } else { 0.0 });
                        if grid {
                            let column_gap = self.num_expr_first(node, &["columnGap", "gap"], 8.0);
                            let stmt = format!("{}.horizontalSpacing = LaghuMaterial.dp({}, {}); {}.verticalSpacing = LaghuMaterial.dp({}, {})",
                                v, v, column_gap, v, v, row_gap);
                            let _ = writeln!(out, "{}{}", indent, stmt);
                            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
                        } else {
                            let stmt = format!("{}.divider = android.graphics.drawable.ColorDrawable({}); {}.dividerHeight = LaghuMaterial.dp({}, {})",
                                v, divider_color, v, v, row_gap);
                            let _ = writeln!(out, "{}{}", indent, stmt);
                            let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, stmt);
                        }
                    }
                    if let Some(a) = node.args.iter().find(|a| a.name.as_deref() == Some("visible")) {
                        let e = kotlin_expr(self.gen, &a.expr);
                        let _ = writeln!(out, "{}{}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE", indent, v, e);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {}.visibility = if ({}) android.view.View.VISIBLE else android.view.View.GONE }}", indent, v, e);
                    }
                    self.apply_a11y(node, &v, out, indent);
                    let sticky = matches!(arg("sticky").map(|a| &a.expr), Some(Expr::Bool(true))) && !grid;
                    if sticky {
                        // Sticky headers (0.31.0): header rows are
                        // flagged in the row string (text part
                        // header = item.<Bool>); an overlay pins
                        // the current section header at the top of
                        // the list viewport while scrolling.
                        let fv = self.fresh(); let ov = self.fresh();
                        let sbg = self.color_expr(node, "stickyBackground")
                            .or_else(|| self.color_expr(node, "background"))
                            .unwrap_or_else(|| "0xFFD8C3A5.toInt()".into());
                        let sfg = self.color_expr(node, "stickyColor")
                            .unwrap_or_else(|| "0xFF22356E.toInt()".into());
                        let _ = writeln!(out, "{}val {} = android.widget.FrameLayout(this).apply {{ clipChildren = false; clipToPadding = false }}", indent, fv);
                        let _ = writeln!(out, "{}{}.addView({}, android.widget.FrameLayout.LayoutParams(-1, -1))", indent, fv, v);
                        let _ = writeln!(out, "{}val {} = TextView(this).apply {{ textSize = 15f; setTypeface(typeface, android.graphics.Typeface.BOLD); setPadding(dp(16), dp(8), dp(16), dp(8)); visibility = android.view.View.GONE }}",
                            indent, ov);
                        let sticky_inset = self.num_expr_first(node, &["stickyInset", "paddingX", "padding"], 0.0);
                        let _ = writeln!(out, "{}{}.addView({}, android.widget.FrameLayout.LayoutParams(-1, -2).apply {{ leftMargin = LaghuMaterial.dp({}, {}); rightMargin = LaghuMaterial.dp({}, {}); topMargin = LaghuMaterial.dp({}, {}) }})",
                            indent, fv, ov, ov, sticky_inset, ov, sticky_inset, ov,
                            self.num_expr(node, "stickyTopInset", 0.0));
                        let sticky_drawable = self.fresh();
                        let _ = writeln!(out, "{}val {} = LaghuMaterialDrawable()", indent, sticky_drawable);
                        let sticky_call = format!(
                            "LaghuMaterial.apply({}, {}, {}, {}, {}, {}, {}, {}, {}, {}, \"{}\", {}, {}, {}, {}); {}.setTextColor({})",
                            ov, sticky_drawable, sbg,
                            self.num_expr_first(node, &["stickyRadius", "radius"], 0.0),
                            self.num_expr_first(node, &["stickyElevation", "elevation"], 0.0),
                            self.color_expr(node, "stickyShadowColor")
                                .or_else(|| self.color_expr(node, "shadowColor"))
                                .unwrap_or_else(|| "0".into()),
                            self.num_expr(node, "shadowAlpha", 0.32),
                            self.num_expr(node, "shadowDx", 0.0),
                            self.num_expr(node, "shadowDy", 0.0),
                            self.num_expr(node, "shadowSoftness", 0.5),
                            c_escape(&self.arg_str(node, "shadowDirection").unwrap_or_else(|| "down".into())),
                            self.color_expr(node, "stickyTopEdgeColor")
                                .or_else(|| self.color_expr(node, "topEdgeColor"))
                                .unwrap_or_else(|| "0".into()),
                            self.num_expr(node, "topEdgeWidth", 0.0),
                            self.color_expr(node, "borderColor").unwrap_or_else(|| "0".into()),
                            self.num_expr(node, "borderWidth", 0.0),
                            ov, sfg);
                        let _ = writeln!(out, "{}{}", indent, sticky_call);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; {} }}", indent, sticky_call);
                        let _ = writeln!(out, "{}{}.setOnScrollListener(object : android.widget.AbsListView.OnScrollListener {{ override fun onScrollStateChanged(view: android.widget.AbsListView?, s: Int) {{}}; override fun onScroll(view: android.widget.AbsListView?, first: Int, visible: Int, total: Int) {{ val h = {}.stickyHeaderFor(first); if (h.isEmpty() || {}.isHeaderRow(first)) {{ {}.visibility = android.view.View.GONE }} else {{ {}.text = h; {}.contentDescription = h; {}.visibility = android.view.View.VISIBLE }} }} }})",
                            indent, v, av, av, ov, ov, ov, ov);
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, LaghuMaterial.dp({}, {})))", indent, parent, fv, fv, height_expr);
                        self.apply_child_layout(node, &fv, out, indent);
                    } else {
                        let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, LaghuMaterial.dp({}, {})))", indent, parent, v, v, height_expr);
                        self.apply_child_layout(node, &v, out, indent);
                    }
                    let _ = writeln!(out, "{}virtualLists.add({}); listAdapters.add({})", indent, v, av);
                    // Row signature (0.31.0): hash every row, not
                    // just first/last — a middle row flipping
                    // state must rebind. O(rows) JNI reads per
                    // refresh; measured ceiling, fine at bench
                    // scale (500-row stress list included).
                    let _ = writeln!(out, "{}var {} = {{ var h = nativeGet{}Count(); for (i in 0 until nativeGet{}Count()) h = h * 31 + nativeGet{}Row(i).hashCode(); h }}()",
                        indent, sv, cap, cap, cap);
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; var nsig = nativeGet{}Count(); for (i in 0 until nativeGet{}Count()) nsig = nsig * 31 + nativeGet{}Row(i).hashCode(); if (nsig != {}) {{ {} = nsig; {}.notifyDataSetChanged(); viewUpdates++ }} }}",
                        indent, cap, cap, cap, sv, sv, av);
                }
                "engineView" => {
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Web content (GeckoView engine)".into(),
                    };
                    let height_expr = self.num_expr(node, "height", 520.0);
                    let _ = writeln!(out, "{}val {} = org.mozilla.geckoview.GeckoView(this).apply {{ contentDescription = \"{}\" }}", indent, v, c_escape(&label));
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, LaghuMaterial.dp({}, {})))", indent, parent, v, v, height_expr);
                    self.apply_child_layout(node, &v, out, indent);
                    let _ = writeln!(out, "{}LaghuFacade.browserAttach(this, {})", indent, v);
                }
                "scene" => {
                    // Background scene layer (0.30.0): clipped
                    // FrameLayout; background canvas behind (the
                    // only layer parallax moves, overscanned by the
                    // shift so translation never reveals a gap),
                    // foreground UI in flow over it. Scroll drives
                    // translation only — no refresh, no idle frames.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Scene".into(),
                    };
                    let height = match arg("height").map(|a| &a.expr) {
                        Some(Expr::Int(n)) => *n,
                        _ => 320,
                    };
                    let parallax = match arg("parallax").map(|a| &a.expr) {
                        Some(Expr::Float(f)) => *f,
                        Some(Expr::Int(n)) => *n as f64,
                        _ => 0.0,
                    };
                    let shift = (parallax.abs() * height as f64).ceil() as i64;
                    let bgv = self.fresh();
                    let fgv = self.fresh();
                    let idx = self.canvas_idx; self.canvas_idx += 1;
                    let renderer = match arg("renderer").map(|a| &a.expr) {
                        Some(Expr::Str(r)) if r == "hwui" => "hwui",
                        _ => "gpu",
                    };
                    let _ = writeln!(out, "{}val {} = android.widget.FrameLayout(this).apply {{ clipChildren = true; clipToPadding = true; contentDescription = \"{}\" }}",
                        indent, v, c_escape(&label));
                    if renderer == "hwui" {
                        let _ = writeln!(out, "{}val {} = LaghuHwuiCanvasView(this, {}.0) {{ pct -> lastCanvasDamagePct = pct; canvasDamageEvents++ }}.apply {{ contentDescription = \"{} background\" }}",
                            indent, bgv, height, c_escape(&label));
                    } else {
                        let _ = writeln!(out, "{}val {} = LaghuCanvasView(this, {{ pct -> lastCanvasDamagePct = pct; canvasDamageEvents++ }}, budgetFrameAllocBytes, {}.0).apply {{ contentDescription = \"{} background\" }}",
                            indent, bgv, height, c_escape(&label));
                    }
                    let _ = writeln!(out, "{}{}.setCommands(nativeCanvasCommands({}), true)", indent, bgv, idx);
                    let _ = writeln!(out, "{}{}.addView({}, android.widget.FrameLayout.LayoutParams(-1, dp({})).apply {{ topMargin = -dp({}) }})",
                        indent, v, bgv, height + 2 * shift, shift);
                    let _ = writeln!(out, "{}canvasViews.add({})", indent, bgv);
                    if parallax != 0.0 {
                        let _ = writeln!(out, "{}sceneLayers.add(Triple({}, {}, dp({})))",
                            indent, bgv, parallax, shift);
                    }
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val cmds = nativeCanvasCommands({}); if (cmds != {}.commandsString) {{ {}.setCommands(cmds, false); viewUpdates++ }} }}",
                        indent, idx, bgv, bgv);
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.VERTICAL }}", indent, fgv);
                    self.apply_no_clip(&fgv, out, indent);
                    self.apply_padding(node, &fgv, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_gap(node, &fgv, true, 0.0, out, indent);
                    let _ = writeln!(out, "{}{}.addView({}, android.widget.FrameLayout.LayoutParams(-1, -1))", indent, v, fgv);
                    self.apply_a11y(node, &v, out, indent);
                    let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, dp({})))", indent, parent, v, height);
                    self.apply_child_layout(node, &v, out, indent);
                    // Foreground children (background is child 0,
                    // already the canvas above).
                    let fg: Vec<UiNode> = node.children.iter().skip(1).cloned().collect();
                    self.parent_stack.push("column".into());
                    self.ui(&fg, &fgv, out, indent);
                    self.parent_stack.pop();
                }
                "sheet" | "dialog" => {
                    // Sheet/dialog primitives (0.30.0): state-driven
                    // overlay; open = state.<Bool> is the single
                    // source of truth, dismissal writes it back.
                    // Sheet anchors to the bottom, full width;
                    // dialog centres with its label as title.
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => if node.kind == "sheet" { "Sheet".into() } else { "Dialog".into() },
                    };
                    let open_field = match arg("open").map(|a| &a.expr) {
                        Some(Expr::Field(_, f)) => Some(f.clone()),
                        _ => None,
                    };
                    let cancelable = !matches!(arg("cancelable").map(|a| &a.expr), Some(Expr::Bool(false)));
                    let cv = self.fresh();
                    let dv = self.fresh();
                    let gv = self.fresh();
                    let _ = writeln!(out, "{}val {} = LinearLayout(this).apply {{ orientation = LinearLayout.VERTICAL; setPadding(dp(16), dp(16), dp(16), dp(16)) }}",
                        indent, cv);
                    self.apply_no_clip(&cv, out, indent);
                    self.apply_padding(node, &cv, (16.0, 16.0, 16.0, 16.0), out, indent);
                    self.apply_gap(node, &cv, true, 12.0, out, indent);
                    self.apply_style(node, &cv, out, indent, false);
                    let _ = writeln!(out, "{}val {} = android.app.Dialog(this).apply {{ setContentView({}); setCancelable({}); setCanceledOnTouchOutside({}) }}",
                        indent, dv, cv, cancelable, cancelable);
                    if self.has_material_args(node) || self.color_expr(node, "background").is_some() {
                        let _ = writeln!(out, "{}{}.window?.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(0)); {}.window?.decorView?.let {{ if (it is android.view.ViewGroup) {{ it.clipChildren = false; it.clipToPadding = false }} }}",
                            indent, dv, dv);
                    }
                    if node.kind == "dialog" {
                        let _ = writeln!(out, "{}{}.setTitle(\"{}\")", indent, dv, c_escape(&label));
                    } else {
                        let _ = writeln!(out, "{}{}.window?.setGravity(android.view.Gravity.BOTTOM); {}.window?.setLayout(-1, -2)",
                            indent, dv, dv);
                    }
                    let _ = writeln!(out, "{}var {} = false", indent, gv);
                    if let Some(field) = &open_field {
                        let cap = cap_first(field);
                        let _ = writeln!(out, "{}{}.setOnDismissListener {{ if (!{} && nativeGet{}()) {{ nativeSet{}(false); persist(); refresh() }} }}",
                            indent, dv, gv, cap, cap);
                        let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val want = nativeGet{}(); if (want && !{}.isShowing) {{ {}.show(); viewUpdates++ }} else if (!want && {}.isShowing) {{ {} = true; {}.dismiss(); {} = false; viewUpdates++ }} }}",
                            indent, cap, dv, dv, dv, gv, dv, gv);
                        let _ = writeln!(out, "{}if (nativeGet{}()) {}.show()", indent, cap, dv);
                    }
                    self.parent_stack.push("column".into());
                    self.ui(&node.children, &cv, out, indent);
                    self.parent_stack.pop();
                }
                "canvas" => {
                    let label = match arg("label").map(|a| &a.expr) {
                        Some(Expr::Str(s)) => s.clone(),
                        _ => "Canvas".into(),
                    };
                    let height = match arg("height").map(|a| &a.expr) {
                        Some(Expr::Int(n)) => *n,
                        _ => 220,
                    };
                    let cover = matches!(arg("cover").map(|a| &a.expr), Some(Expr::Bool(true)));
                    let idx = self.canvas_idx; self.canvas_idx += 1;
                    let renderer = match arg("renderer").map(|a| &a.expr) {
                        Some(Expr::Str(r)) if r == "hwui" => "hwui",
                        _ => "gpu",
                    };
                    if renderer == "hwui" {
                        let _ = writeln!(out, "{}val {} = LaghuHwuiCanvasView(this, {}.0, {}) {{ pct -> lastCanvasDamagePct = pct; canvasDamageEvents++ }}.apply {{ contentDescription = \"{}\" }}",
                            indent, v, height, cover, c_escape(&label));
                    } else {
                        let _ = writeln!(out, "{}val {} = LaghuCanvasView(this, {{ pct -> lastCanvasDamagePct = pct; canvasDamageEvents++ }}, budgetFrameAllocBytes, {}.0, {}).apply {{ contentDescription = \"{}\" }}",
                            indent, v, height, cover, c_escape(&label));
                    }
                    let _ = writeln!(out, "{}{}.setCommands(nativeCanvasCommands({}), true)", indent, v, idx);
                    self.apply_style(node, &v, out, indent, false);
                    self.apply_padding(node, &v, (0.0, 0.0, 0.0, 0.0), out, indent);
                    self.apply_a11y(node, &v, out, indent);
                    // Landscape fit: the logical 360xheight box is
                    // height-bound on a wide surface, so a fixed dp
                    // height letterboxes the aperture tiny in the
                    // centre (Channel 3L 0.3.4 device recording).
                    // In landscape the canvas view grows to the
                    // short axis (minus title/readout room); the
                    // uniform scale then fills it, exact aspect
                    // kept, controls below reachable by scroll.
                    let reserve = if self.gen.fullscreen { 0 } else { 72 };
                    let _ = writeln!(out, "{}val canvasHdp{} = if (resources.configuration.screenWidthDp > resources.configuration.screenHeightDp) maxOf({}, resources.configuration.screenHeightDp - {}) else {}", indent, idx, height, reserve, height);
                    let _ = writeln!(out, "{}{}.addView({}, LinearLayout.LayoutParams(-1, dp(canvasHdp{})))", indent, parent, v, idx);
                    self.apply_child_layout(node, &v, out, indent);
                    let _ = writeln!(out, "{}canvasViews.add({})", indent, v);
                    // Retained + damage: only a changed display list
                    // invalidates, and only the changed commands' bounds.
                    let _ = writeln!(out, "{}updaters.add {{ viewChecks++; val cmds = nativeCanvasCommands({}); if (cmds != {}.commandsString) {{ {}.setCommands(cmds, false); viewUpdates++ }} }}",
                        indent, idx, v, v);
                }
                _ => {}
            }
        }
    }
}

// Generated only for apps declaring a canvas (0.7.0). Draws the native
// display list with Android Canvas — hardware-accelerated HWUI where the
// window allows it, NOT Laghu's own GPU pipeline (spec Open Decision 3).
// Damage: setCommands diffs old vs new commands and invalidate()s only
// the union of changed bounds; the callback reports that area as a
// percentage of the view.
pub(crate) const EXT_FRAME_REGISTRY: &str = r##"
// External-frame producer seam (seam 0.1): Laghu declares an
// extFrame slot in the canvas display list; the host owns the OES
// texture and SurfaceTexture and hands its Surface to app glue.
// Glue convention: a no-arg class named ExtFrameGlue in the app
// package (custom android/*.kt source) implementing this interface.
// The producer kind is an opaque Int from Laghu state (bench:
// 0=none, 1=pattern, 2=video); the generic host never interprets it.
// Absent glue is labelled in stats (glue=absent) and the aperture
// shows blank dark glass, never a stale frame.
interface LaghuExtFrameProducer {
    fun attach(context: Context, slot: Int, kind: Int, surface: android.view.Surface)
    fun detach(slot: Int)
}
object LaghuExtFrames {
    @Volatile var glueLabel: String = "absent"
        private set
    @Volatile var glueError: String = ""
        private set
    private var producer: LaghuExtFrameProducer? = null
    private var triedGlue = false
    // Canvas-published measurements, read by the extStats facade.
    @Volatile var canvasStatsProvider: (() -> String)? = null
    @Synchronized fun ensureGlue(context: Context): LaghuExtFrameProducer? {
        if (triedGlue) return producer
        triedGlue = true
        try {
            val cls = Class.forName(context.packageName + ".ExtFrameGlue")
            val inst = cls.getDeclaredConstructor().newInstance()
            producer = inst as LaghuExtFrameProducer
            glueLabel = "present"
        } catch (e: ClassNotFoundException) {
            glueLabel = "absent"
        } catch (e: Throwable) {
            glueLabel = "error"
            glueError = e.javaClass.simpleName + ":" + (e.message ?: "")
        }
        return producer
    }
    fun attach(context: Context, slot: Int, kind: Int, surface: android.view.Surface): Boolean {
        val p = ensureGlue(context) ?: return false
        return try {
            p.attach(context, slot, kind, surface)
            true
        } catch (e: Throwable) {
            glueLabel = "error"
            glueError = e.javaClass.simpleName + ":" + (e.message ?: "")
            false
        }
    }
    fun detach(slot: Int) {
        try { producer?.detach(slot) } catch (e: Throwable) {
            glueError = e.javaClass.simpleName + ":" + (e.message ?: "")
        }
    }
    fun stats(): String {
        val canvas = try { canvasStatsProvider?.invoke() ?: "canvas=none" }
            catch (e: Throwable) { "canvasStatsError=" + e.javaClass.simpleName }
        return "extGlue=" + glueLabel +
            (if (glueError.isEmpty()) "" else " extGlueError=" + glueError.replace(' ', '_')) +
            " " + canvas
    }
}
"##;

// Pointer pad (seam 0.4): host delivers one batch per MotionEvent
// (Android already coalesces moves to vsync; historical samples are
// included, hist=1). Batch = header line of scaled-integer tokens
// (milli-units: normalised coords/pressure/size, pinch scale where
// 1000 = gesture-start span) plus one sample line per pointer
// sample: s id=<id> phase=<down|move|up|cancel> x= y= p= sz= t=
// hist=<0|1>. Laghu derives gestures as pure functions over the
// header (fieldInt); the host computes only raw geometry summary
// (span/travel/drag), never policy (no tap/pinch thresholds here).
// Energy: the view invalidates only on touch events; no frame
// callback, no polling. draws/batches/samples counters make idle
// cost provable via pointerStats. Cancel clears every pointer:
// nothing can stick. Rotation/process death clears the view and
// with it all transient pointer state (never persisted: the UI
// glue clears the bound field after the handler, before persist).
pub(crate) const PAD_VIEW: &str = r##"
object LaghuPadStats {
    @Volatile var batches = 0L
    @Volatile var samples = 0L
    @Volatile var draws = 0L
    @Volatile var activePointers = 0
    @Volatile var lastBatchSamples = 0
    @Volatile var lastPhase: String = "none"
    fun stats(): String = "pad batches=" + batches + " samples=" + samples +
        " draws=" + draws + " activePointers=" + activePointers +
        " lastBatchSamples=" + lastBatchSamples + " lastPhase=" + lastPhase +
        " idle=event-driven(no frame callback; draws move only on touch)"
}
class LaghuPadView(context: Context, private val padLabel: String,
                   private val overlay: Boolean = false,
                   private val onBatch: (String) -> Unit) : View(context) {
    private val bgPaint = android.graphics.Paint().apply { color = 0xFF20242C.toInt() }
    private val dotPaint = android.graphics.Paint().apply {
        color = 0xFF7FD4FF.toInt(); isAntiAlias = true
    }
    private val textPaint = android.graphics.Paint().apply {
        color = 0xFFD8DEE9.toInt(); textSize = 36f; isAntiAlias = true
    }
    private val pointers = LinkedHashMap<Int, FloatArray>()
    private var gestureStartMs = 0L
    private var startCx = 0f
    private var startCy = 0f
    private var maxPointers = 0
    private var travelPx = 0f
    private var pinchStartSpan = 0f
    init {
        contentDescription = padLabel
        isFocusable = true
        isClickable = true
    }
    override fun onDraw(canvas: android.graphics.Canvas) {
        super.onDraw(canvas)
        LaghuPadStats.draws++
        if (!overlay) {
            canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), bgPaint)
            canvas.drawText(padLabel, 24f, 48f, textPaint)
        }
        for ((_, pos) in pointers) {
            canvas.drawCircle(pos[0], pos[1], 42f, dotPaint)
        }
    }
    override fun performClick(): Boolean {
        super.performClick()
        return true
    }
    private fun milli(v: Float, extent: Int): Int =
        if (extent <= 0) 0 else (v / extent * 1000f).toInt().coerceIn(0, 1000)
    override fun onTouchEvent(ev: android.view.MotionEvent): Boolean {
        parent?.requestDisallowInterceptTouchEvent(true)
        val action = ev.actionMasked
        val phase = when (action) {
            android.view.MotionEvent.ACTION_DOWN -> "down"
            android.view.MotionEvent.ACTION_POINTER_DOWN -> "pointerDown"
            android.view.MotionEvent.ACTION_MOVE -> "move"
            android.view.MotionEvent.ACTION_POINTER_UP -> "pointerUp"
            android.view.MotionEvent.ACTION_UP -> "up"
            android.view.MotionEvent.ACTION_CANCEL -> "cancel"
            else -> "other"
        }
        if (action == android.view.MotionEvent.ACTION_DOWN) {
            pointers.clear()
            gestureStartMs = ev.eventTime
            startCx = ev.getX(0); startCy = ev.getY(0)
            maxPointers = 1; travelPx = 0f; pinchStartSpan = 0f
        }
        val lines = StringBuilder()
        var sampleCount = 0
        var histCount = 0
        // Historical samples first (batched by Android between vsyncs).
        if (action == android.view.MotionEvent.ACTION_MOVE) {
            for (h in 0 until ev.historySize) {
                for (i in 0 until ev.pointerCount) {
                    lines.append("\ns id=").append(ev.getPointerId(i))
                        .append(" phase=move")
                        .append(" x=").append(milli(ev.getHistoricalX(i, h), width))
                        .append(" y=").append(milli(ev.getHistoricalY(i, h), height))
                        .append(" p=").append((ev.getHistoricalPressure(i, h) * 1000f).toInt())
                        .append(" sz=").append((ev.getHistoricalSize(i, h) * 1000f).toInt())
                        .append(" t=").append(ev.getHistoricalEventTime(h))
                        .append(" hist=1")
                    sampleCount++; histCount++
                }
            }
        }
        val actionIndex = ev.actionIndex
        for (i in 0 until ev.pointerCount) {
            val id = ev.getPointerId(i)
            val x = ev.getX(i); val y = ev.getY(i)
            val samplePhase = when {
                action == android.view.MotionEvent.ACTION_CANCEL -> "cancel"
                i == actionIndex && (action == android.view.MotionEvent.ACTION_DOWN ||
                    action == android.view.MotionEvent.ACTION_POINTER_DOWN) -> "down"
                i == actionIndex && (action == android.view.MotionEvent.ACTION_UP ||
                    action == android.view.MotionEvent.ACTION_POINTER_UP) -> "up"
                else -> "move"
            }
            lines.append("\ns id=").append(id)
                .append(" phase=").append(samplePhase)
                .append(" x=").append(milli(x, width))
                .append(" y=").append(milli(y, height))
                .append(" p=").append((ev.getPressure(i) * 1000f).toInt())
                .append(" sz=").append((ev.getSize(i) * 1000f).toInt())
                .append(" t=").append(ev.eventTime)
                .append(" hist=0")
            sampleCount++
            if (samplePhase == "up" || samplePhase == "cancel") {
                pointers.remove(id)
            } else {
                pointers[id] = floatArrayOf(x, y)
            }
        }
        if (action == android.view.MotionEvent.ACTION_CANCEL) pointers.clear()
        val active = pointers.size
        if (active > maxPointers) maxPointers = active
        if (ev.pointerCount > maxPointers &&
            action != android.view.MotionEvent.ACTION_UP &&
            action != android.view.MotionEvent.ACTION_CANCEL) {
            maxPointers = ev.pointerCount
        }
        // Raw geometry summary (no policy thresholds host-side).
        var cx = 0f; var cy = 0f
        for ((_, pos) in pointers) { cx += pos[0]; cy += pos[1] }
        if (active > 0) { cx /= active; cy /= active }
        // Ended geometry from the EVENT centroid: on ACTION_UP
        // the lifting pointer has already left the active map,
        // so drag from active pointers is always 0 and an ended
        // swipe could never fire (Channel 3L 0.3.0 device defect:
        // swipe up/down changed no channels). The event still
        // carries the lifting pointer's final position.
        var evDragCx = cx; var evDragCy = cy
        if (active == 0 && ev.pointerCount > 0) {
            var ex = 0f; var ey = 0f
            for (i in 0 until ev.pointerCount) { ex += ev.getX(i); ey += ev.getY(i) }
            evDragCx = ex / ev.pointerCount; evDragCy = ey / ev.pointerCount
        }
        val dragDx = evDragCx - startCx
        val dragDy = evDragCy - startCy
        val travel = kotlin.math.hypot(dragDx, dragDy)
        if (maxPointers == 1 && travel > travelPx) travelPx = travel
        var span = 0f
        if (active >= 2) {
            val pts = pointers.values.toList()
            span = kotlin.math.hypot(pts[0][0] - pts[1][0], pts[0][1] - pts[1][1])
            if (pinchStartSpan <= 0f) pinchStartSpan = span
        }
        val pinchMilli = if (pinchStartSpan > 0f && span > 0f) {
            (span / pinchStartSpan * 1000f).toInt()
        } else 0
        val ended = action == android.view.MotionEvent.ACTION_UP ||
            action == android.view.MotionEvent.ACTION_CANCEL
        val header = "pad batch=" + (LaghuPadStats.batches + 1) +
            " phase=" + phase +
            " pointers=" + active +
            " maxPointers=" + maxPointers +
            " samples=" + sampleCount +
            " hist=" + histCount +
            " pinchMilli=" + pinchMilli +
            " spanMilli=" + milli(span, width) +
            " dragDxMilli=" + (if (width > 0) (dragDx / width * 1000f).toInt() else 0) +
            " dragDyMilli=" + (if (height > 0) (dragDy / height * 1000f).toInt() else 0) +
            " travelMilli=" + milli(travelPx, width) +
            " endXMilli=" + milli(evDragCx, width) +
            " endYMilli=" + milli(evDragCy, height) +
            " gestureMs=" + (ev.eventTime - gestureStartMs) +
            " ended=" + (if (ended) 1 else 0) +
            " cancelled=" + (if (action == android.view.MotionEvent.ACTION_CANCEL) 1 else 0) +
            " t=" + ev.eventTime
        LaghuPadStats.batches++
        LaghuPadStats.samples += sampleCount
        LaghuPadStats.activePointers = active
        LaghuPadStats.lastBatchSamples = sampleCount
        LaghuPadStats.lastPhase = phase
        onBatch(header + lines.toString())
        if (ended) {
            pointers.clear()
            maxPointers = 0; travelPx = 0f; pinchStartSpan = 0f
            LaghuPadStats.activePointers = 0
        }
        invalidate()
        return true
    }
}
"##;

pub(crate) const CANVAS_VIEW: &str = r##"
// Own GPU pipeline (Phase 5, 0.25.0): GLES display-list renderer
// behind the existing canvas element. Decision spike (recorded in
// README): GLES3-capable context with an ES2-shader subset chosen
// over Vulkan (driver/validation complexity, no measured need at
// display-list scale) and Skia (multi-MB native bulk vs Laghu size
// budgets; text shaping stays platform Paint into a glyph atlas,
// labelled). HWUI Canvas remains as renderer="hwui" fallback/A-B.
// Render-on-change: RENDERMODE_WHEN_DIRTY, requestRender only when
// the display list changed; damage = scissor union of changed
// command bounds (full redraw inside scissor, labelled). Budget-
// aware: atlas/vertex/cache caps derive from frameAllocBudgetBytes.
class LaghuCanvasView(context: Context, private val onDamage: (Double) -> Unit,
                      private val budgetBytes: Long = 262144L,
                      private val logicalHeight: Double = 220.0,
                      private val cover: Boolean = false) :
    android.opengl.GLSurfaceView(context), android.opengl.GLSurfaceView.Renderer {
    var commandsString: String = ""
        private set
    private class Cmd(var kind: String = "", val nums: DoubleArray = DoubleArray(16),
                      var color: String = "", var color2: String = "",
                      var gradient: Boolean = false, var stroke: Boolean = false,
                      var text: String = "", var font: String = "-",
                      var bg: String = "-")
    // No Cmd pool in the GL canvas: published command lists are read
    // on the GL thread while setCommands runs on the UI thread, so a
    // recycled Cmd would be mutated under an in-flight draw (torn
    // frame: hand/dial from two epochs — the Clock stopwatch ghost).
    // Display lists are a handful of commands; allocate fresh, publish
    // immutable snapshots, let GC take the old list.
    @Volatile private var cmds: List<Cmd> = emptyList()
    private var cmdLines: List<String> = emptyList()
    @Volatile var poolReused = 0; @Volatile var poolAllocated = 0
    @Volatile var gpuOk = false; @Volatile var gpuError = ""
    @Volatile var shaderFallback = false
    @Volatile var glRenderer = ""; @Volatile var glVersion = ""
    @Volatile var drawFrames = 0L; @Volatile var lastDrawMs = 0.0
    @Volatile var crtFlags = 0 // scanlines|aperture|vignette|curvature
    private val atlasCapPx = if (budgetBytes in 1..65536) 512 else 1024
    private val vertexCap = if (budgetBytes in 1..65536) 8192 else 32768
    init {
        try {
            setEGLContextClientVersion(3)
            setRenderer(this)
            renderMode = RENDERMODE_WHEN_DIRTY
            preserveEGLContextOnPause = true
        } catch (e: Throwable) { gpuError = e.javaClass.simpleName + ":" + (e.message ?: "") }
        LaghuExtFrames.canvasStatsProvider = { stats() }
    }
    fun stats(): String = "renderer=" + (if (gpuOk) "LaghuGPU-GLES" else "LaghuGPU-unavailable") +
        " glRenderer=" + glRenderer.replace(' ', '_') + " glVersion=" + glVersion.replace(' ', '_') +
        " gpuOk=" + gpuOk + (if (gpuError.isEmpty()) "" else " gpuError=" + gpuError.replace(' ', '_')) +
        " drawFrames=" + drawFrames + " lastDrawMs=" + String.format(java.util.Locale.US, "%.3f", lastDrawMs) +
        " atlasCapPx=" + atlasCapPx + " vertexCap=" + vertexCap +
        " poolReused=" + poolReused + " poolAllocated=" + poolAllocated +
        " crtFlags=" + crtFlags + " curvatureCoeff=0.07" +
        " renderOnChange=WHEN_DIRTY damage=full-redraw(damage-stat-only)" +
        (if (shaderFallback) " shaderFallback=simple-labelled" else "") +
        " " + extStatsText()
    fun trimPool(): String {
        val pooled = 0
        queueEvent { deleteGlResources() }
        return "canvasPoolTrimmed=" + pooled + " gpuTexturesTrimmed=queued" +
            " poolReused=" + poolReused + " poolAllocated=" + poolAllocated
    }
    private fun obtainCmd(): Cmd { poolAllocated++; return Cmd() }
    fun setCommands(encoded: String, initial: Boolean) {
        if (encoded == commandsString && !initial) return
        val lines = encoded.lines().filter { it.isNotEmpty() }
        val parsed = lines.mapNotNull { parse(it) }
        val old = cmds; val oldLines = cmdLines
        commandsString = encoded; cmds = parsed; cmdLines = lines
        crtFlags = parsed.firstOrNull { it.kind == "crt" }?.nums?.get(0)?.toInt() ?: 0
        val extCmd = parsed.firstOrNull { it.kind == "extframe" }
        if (extCmd != null) {
            extSlot = extCmd.nums[0].toInt()
            val newFrameW = maxOf(extCmd.nums[6].toInt(), 1)
            val newFrameH = maxOf(extCmd.nums[7].toInt(), 1)
            if (newFrameW != extFrameW || newFrameH != extFrameH) {
                extFrameW = newFrameW; extFrameH = newFrameH
                queueEvent { extSurfaceTexture?.setDefaultBufferSize(newFrameW, newFrameH) }
            }
            val newProducer = extCmd.nums[1].toInt()
            if (newProducer != extProducerKind) {
                extProducerKind = newProducer
                extHasFrame = false
                extSyncProducer()
            }
            val newContinuous = extCmd.nums[12] > 0.5
            if (newContinuous != extContinuous) {
                extContinuous = newContinuous
                renderMode = if (newContinuous) RENDERMODE_CONTINUOUSLY else RENDERMODE_WHEN_DIRTY
            }
        }
        if (initial || old.isEmpty() || width == 0 || height == 0) {
            damageRect = null; requestRender(); return
        }
        var dirty: Rect? = null
        val n = maxOf(old.size, parsed.size)
        for (i in 0 until n) {
            if (oldLines.getOrNull(i) == lines.getOrNull(i)) continue
            for (c in listOfNotNull(old.getOrNull(i), parsed.getOrNull(i))) {
                if (c.kind == "crt" || c.kind == "extframe") { dirty = Rect(0, 0, width, height); continue }
                val r = boundsPx(c)
                dirty = if (dirty == null) r else Rect(minOf(dirty.left, r.left), minOf(dirty.top, r.top),
                                                       maxOf(dirty.right, r.right), maxOf(dirty.bottom, r.bottom))
            }
        }
        if (dirty == null) return
        val areaPct = dirty.width().toDouble() * dirty.height().toDouble() /
            (width.toDouble() * height.toDouble()) * 100.0
        onDamage(minOf(areaPct, 100.0))
        damageRect = dirty
        requestRender()
    }
    @Volatile private var damageRect: Rect? = null
    private fun parse(line: String): Cmd? {
        val p = line.split("\t")
        fun d(i: Int) = p.getOrNull(i)?.toDoubleOrNull() ?: 0.0
        val c = obtainCmd()
        when (p[0]) {
            "rect" -> { c.kind = "rect"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4)
                c.color = p.getOrElse(5) { "teal" }; c.color2 = p.getOrElse(6) { "navy" }
                c.gradient = p.getOrNull(7) == "1"; c.stroke = p.getOrNull(8) == "1"; c.text = "" }
            "circle" -> { c.kind = "circle"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "teal" }; c.color2 = p.getOrElse(5) { "navy" }
                c.gradient = p.getOrNull(6) == "1"; c.stroke = p.getOrNull(7) == "1"; c.text = "" }
            "line" -> { c.kind = "line"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4); c.nums[4]=d(6)
                c.color = p.getOrElse(5) { "white" }; c.color2 = ""; c.gradient = false; c.stroke = false; c.text = "" }
            "text" -> { c.kind = "text"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "white" }; c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.drop(5).joinToString("\t") }
            "mtext" -> { c.kind = "mtext"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "white" }; c.nums[3]=d(5); c.nums[4]=d(6)
                c.nums[5]=d(7); c.nums[6]=d(8); c.font = p.getOrElse(9) { "-" }
                c.nums[7]=d(10); c.nums[8]=d(11); c.bg = p.getOrElse(12) { "-" }
                c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.drop(13).joinToString("\t") }
            "layer" -> { c.kind = "layer"; c.nums[0]=d(1); c.nums[1]=d(2); c.color=""; c.text="" }
            "endlayer" -> { c.kind = "endlayer"; c.color=""; c.text="" }
            "crt" -> { c.kind = "crt"; c.nums[0] = d(1); c.color = ""; c.text = "" }
            "image" -> { c.kind = "image"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4)
                c.color = ""; c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.getOrElse(5) { "" } }
            "extframe" -> { c.kind = "extframe"
                for (i in 0..12) c.nums[i] = d(i + 1)
                c.color = ""; c.color2 = ""; c.gradient = false; c.stroke = false; c.text = "" }
            else -> { return null }
        }
        return c
    }
    // Logical 360 x logicalHeight space, uniform scale, centred:
    // a circle stays round at any declared height (Clock 0.1.1 dial
    // was a tall ellipse under the old fixed 360x220 stretch).
    private fun sScale() = if (cover) maxOf(width / 360.0, height / logicalHeight) else minOf(width / 360.0, height / logicalHeight)
    private fun sx(x: Double) = ((width - 360.0 * sScale()) / 2.0 + x * sScale()).toFloat()
    private fun sy(y: Double) = ((height - logicalHeight * sScale()) / 2.0 + y * sScale()).toFloat()
    private fun boundsPx(c: Cmd): Rect {
        val pad = 4
        val r = when (c.kind) {
            "rect" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1]).toInt(),
                           sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[3]).toInt())
            "circle" -> Rect(sx(c.nums[0] - c.nums[2]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                             sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[2]).toInt())
            "line" -> Rect(minOf(sx(c.nums[0]), sx(c.nums[2])).toInt(), minOf(sy(c.nums[1]), sy(c.nums[3])).toInt(),
                           maxOf(sx(c.nums[0]), sx(c.nums[2])).toInt(), maxOf(sy(c.nums[1]), sy(c.nums[3])).toInt())
            "image" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1]).toInt(),
                            sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[3]).toInt())
            "extframe" -> Rect(sx(c.nums[2]).toInt(), sy(c.nums[3]).toInt(),
                               sx(c.nums[2] + c.nums[4]).toInt(), sy(c.nums[3] + c.nums[5]).toInt())
            "mtext" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                         sx(c.nums[0] + maxOf(c.nums[3], c.text.length * c.nums[2] * 0.7)).toInt(),
                         sy(c.nums[1] + c.nums[2] * maxOf(1.0, c.nums[6])).toInt())
            "layer", "endlayer" -> Rect(0, 0, width, height)
            else -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                         sx(c.nums[0] + c.text.length * c.nums[2] * 0.7).toInt(), sy(c.nums[1]).toInt())
        }
        r.inset(-pad, -pad)
        r.left = maxOf(r.left, 0); r.top = maxOf(r.top, 0)
        r.right = minOf(r.right, width); r.bottom = minOf(r.bottom, height)
        return r
    }
    private fun colorOf(name: String): FloatArray = when (name) {
        "navy" -> floatArrayOf(10/255f, 25/255f, 47/255f, 1f)
        "teal" -> floatArrayOf(0f, 128/255f, 128/255f, 1f)
        "green" -> floatArrayOf(80/255f, 220/255f, 120/255f, 1f)
        "darkgreen" -> floatArrayOf(60/255f, 160/255f, 90/255f, 1f)
        "amber" -> floatArrayOf(240/255f, 200/255f, 60/255f, 1f)
        "red" -> floatArrayOf(220/255f, 80/255f, 80/255f, 1f)
        "blue" -> floatArrayOf(80/255f, 140/255f, 240/255f, 1f)
        "purple" -> floatArrayOf(150/255f, 100/255f, 220/255f, 1f)
        "white" -> floatArrayOf(1f, 1f, 1f, 1f)
        "black" -> floatArrayOf(0f, 0f, 0f, 1f)
        "gray" -> floatArrayOf(140/255f, 140/255f, 140/255f, 1f)
        "orange" -> floatArrayOf(240/255f, 140/255f, 60/255f, 1f)
        "pink" -> floatArrayOf(240/255f, 120/255f, 180/255f, 1f)
        "cyan" -> floatArrayOf(80/255f, 220/255f, 220/255f, 1f)
        else -> {
            val h = name.removePrefix("#")
            val v = h.toLongOrNull(16)
            if (v != null && h.length == 6) floatArrayOf(
                ((v shr 16) and 255) / 255f, ((v shr 8) and 255) / 255f, (v and 255) / 255f, 1f)
            else if (v != null && h.length == 8) floatArrayOf(
                ((v shr 16) and 255) / 255f, ((v shr 8) and 255) / 255f, (v and 255) / 255f,
                ((v shr 24) and 255) / 255f)
            else floatArrayOf(0f, 128/255f, 128/255f, 1f)
        }
    }
    // ---- GL resources (GL thread only) ----
    private var prog = 0; private var aPos = 0; private var aCol = 0; private var aUv = 0
    private var uTex = 0; private var uUseTex = 0; private var uCrt = 0; private var uRes = 0
    private var surfW = 1; private var surfH = 1
    private val atlas = HashMap<String, IntArray>() // key -> texId,w,h
    private fun compile(type: Int, src: String): Int {
        val s = android.opengl.GLES20.glCreateShader(type)
        android.opengl.GLES20.glShaderSource(s, src)
        android.opengl.GLES20.glCompileShader(s)
        val ok = IntArray(1)
        android.opengl.GLES20.glGetShaderiv(s, android.opengl.GLES20.GL_COMPILE_STATUS, ok, 0)
        if (ok[0] == 0) { gpuError = "shader:" + android.opengl.GLES20.glGetShaderInfoLog(s).take(120).replace(' ', '_'); return 0 }
        return s
    }
    private val imageTex = HashMap<String, Int>()
    private fun assetTexture(name: String): Int {
        imageTex[name]?.let { return it }
        val bmp = try {
            context.assets.open(name).use { android.graphics.BitmapFactory.decodeStream(it) }
        } catch (e: Throwable) { null }
        if (bmp == null) { imageTex[name] = 0; return 0 }
        val ids = IntArray(1)
        android.opengl.GLES20.glGenTextures(1, ids, 0)
        android.opengl.GLES20.glBindTexture(android.opengl.GLES20.GL_TEXTURE_2D, ids[0])
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_MIN_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_MAG_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_WRAP_S, android.opengl.GLES20.GL_CLAMP_TO_EDGE)
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_WRAP_T, android.opengl.GLES20.GL_CLAMP_TO_EDGE)
        android.opengl.GLUtils.texImage2D(android.opengl.GLES20.GL_TEXTURE_2D, 0, bmp, 0)
        bmp.recycle()
        imageTex[name] = ids[0]
        return ids[0]
    }
    private fun deleteGlResources() {
        for ((_, v) in atlas) android.opengl.GLES20.glDeleteTextures(1, intArrayOf(v[0]), 0)
        atlas.clear()
        for ((_, v) in imageTex) if (v != 0) android.opengl.GLES20.glDeleteTextures(1, intArrayOf(v), 0)
        imageTex.clear()
    }
    override fun onSurfaceCreated(gl: javax.microedition.khronos.opengles.GL10?,
                                  cfg: javax.microedition.khronos.egl.EGLConfig?) {
        glRenderer = android.opengl.GLES20.glGetString(android.opengl.GLES20.GL_RENDERER) ?: ""
        glVersion = android.opengl.GLES20.glGetString(android.opengl.GLES20.GL_VERSION) ?: ""
        val vs = compile(android.opengl.GLES20.GL_VERTEX_SHADER,
            "attribute vec2 aPos; attribute vec4 aCol; attribute vec2 aUv;" +
            "uniform mediump float uCrt; varying mediump vec4 vCol; varying mediump vec2 vUv;" +
            // Curvature (0.25.2): geometric barrel displacement, coeff
            // 0.07 (corner scale 0.86, edge-mid 0.93) — visible, not
            // fisheye. 0.25.0 had edge darkening only and the maintainer could
            // not see it on device; other CRT effects unchanged.
            "void main(){ vec2 p = aPos;" +
            " if (mod(floor(uCrt / 8.0), 2.0) > 0.5) p *= 1.0 - 0.07 * dot(p, p);" +
            " gl_Position = vec4(p, 0.0, 1.0); vCol = aCol; vUv = aUv; }")
        val fs = compile(android.opengl.GLES20.GL_FRAGMENT_SHADER,
            "precision mediump float; varying mediump vec4 vCol; varying mediump vec2 vUv;" +
            "uniform sampler2D uTex; uniform float uUseTex; uniform mediump float uCrt; uniform vec2 uRes;" +
            "void main(){ vec4 c = vCol;" +
            " if (uUseTex > 1.5) { vec4 t = texture2D(uTex, vUv); c = vec4(t.rgb * vCol.rgb, vCol.a * t.a); }" +
            " else if (uUseTex > 0.5) { vec4 t = texture2D(uTex, vUv); c = vec4(vCol.rgb, vCol.a * t.a); }" +
            " float f = floor(uCrt + 0.5);" +
            " if (f > 0.5) { vec2 px = gl_FragCoord.xy;" +
            "   if (mod(f, 2.0) > 0.5) c.rgb *= 0.72 + 0.28 * step(1.0, mod(px.y, 3.0));" + // scanlines
            "   if (mod(floor(f / 2.0), 2.0) > 0.5) { float m = mod(px.x, 3.0);" + // aperture grille
            "     c.rgb *= vec3(m < 1.0 ? 1.15 : 0.85, (m >= 1.0 && m < 2.0) ? 1.15 : 0.85, m >= 2.0 ? 1.15 : 0.85); }" +
            "   if (mod(floor(f / 4.0), 2.0) > 0.5) { vec2 q = px / uRes - 0.5;" + // vignette
            "     c.rgb *= 1.0 - 0.55 * dot(q, q) * 2.0; }" +
            "   if (mod(floor(f / 8.0), 2.0) > 0.5) { vec2 q = px / uRes - 0.5;" + // curvature edge darkening (~2x area vs 0.25.0: threshold 0.30 -> 0.22)
            "     float d = dot(q, q); if (d > 0.22) c.rgb *= max(0.0, 1.0 - (d - 0.22) * 6.0); }" +
            " }" +
            " gl_FragColor = c; }")
        fun linkProgram(v: Int, f: Int): Boolean {
            if (v == 0 || f == 0) return false
            prog = android.opengl.GLES20.glCreateProgram()
            android.opengl.GLES20.glAttachShader(prog, v)
            android.opengl.GLES20.glAttachShader(prog, f)
            android.opengl.GLES20.glLinkProgram(prog)
            val ok = IntArray(1)
            android.opengl.GLES20.glGetProgramiv(prog, android.opengl.GLES20.GL_LINK_STATUS, ok, 0)
            if (ok[0] == 0) gpuError = "link:" +
                android.opengl.GLES20.glGetProgramInfoLog(prog).take(120).replace(' ', '_')
            return ok[0] != 0
        }
        gpuOk = linkProgram(vs, fs)
        if (!gpuOk) {
            // Never silent black: retry a minimal shader (no CRT flag
            // math); gpuError keeps the original failure, stats label
            // shaderFallback=simple-labelled.
            val svs = compile(android.opengl.GLES20.GL_VERTEX_SHADER,
                "attribute vec2 aPos; attribute vec4 aCol; attribute vec2 aUv;" +
                "varying mediump vec4 vCol; varying mediump vec2 vUv;" +
                "void main(){ gl_Position = vec4(aPos, 0.0, 1.0); vCol = aCol; vUv = aUv; }")
            val sfs = compile(android.opengl.GLES20.GL_FRAGMENT_SHADER,
                "precision mediump float; varying mediump vec4 vCol; varying mediump vec2 vUv;" +
                "uniform sampler2D uTex; uniform float uUseTex;" +
                "void main(){ vec4 c = vCol;" +
                " if (uUseTex > 1.5) { vec4 t = texture2D(uTex, vUv); c = vec4(t.rgb * vCol.rgb, vCol.a * t.a); }" +
            " else if (uUseTex > 0.5) { vec4 t = texture2D(uTex, vUv); c = vec4(vCol.rgb, vCol.a * t.a); }" +
                " gl_FragColor = c; }")
            shaderFallback = linkProgram(svs, sfs)
            gpuOk = shaderFallback
            if (!gpuOk) return
        }
        aPos = android.opengl.GLES20.glGetAttribLocation(prog, "aPos")
        aCol = android.opengl.GLES20.glGetAttribLocation(prog, "aCol")
        aUv = android.opengl.GLES20.glGetAttribLocation(prog, "aUv")
        uTex = android.opengl.GLES20.glGetUniformLocation(prog, "uTex")
        uUseTex = android.opengl.GLES20.glGetUniformLocation(prog, "uUseTex")
        uCrt = android.opengl.GLES20.glGetUniformLocation(prog, "uCrt")
        uRes = android.opengl.GLES20.glGetUniformLocation(prog, "uRes")
        atlas.clear()
        setupExtGl()
    }
    override fun onSurfaceChanged(gl: javax.microedition.khronos.opengles.GL10?, w: Int, h: Int) {
        surfW = maxOf(w, 1); surfH = maxOf(h, 1)
        android.opengl.GLES20.glViewport(0, 0, surfW, surfH)
        extRecoverIfNeeded()
    }
    private fun gScale() = if (cover) maxOf(surfW / 360.0, surfH / logicalHeight) else minOf(surfW / 360.0, surfH / logicalHeight)
    private fun ndcX(x: Double) = (((surfW - 360.0 * gScale()) / 2.0 + x * gScale()) / surfW * 2.0 - 1.0).toFloat()
    private fun ndcY(y: Double) = (1.0 - ((surfH - logicalHeight * gScale()) / 2.0 + y * gScale()) / surfH * 2.0).toFloat()
    private fun textTexture(text: String, sizePx: Float): IntArray =
        textTextureMeasured(text, sizePx, 0f, 0, false, 1, "-")
    // Measured canvas text (0.30.0 F2/F3): Paint measures with the
    // declared font role at the (font-scaled) size; LaghuText.layout
    // ellipsizes/wraps to maxWidthPx and caps lines; the bitmap is
    // exactly the measured bounds, so text cannot run outside its
    // declared rect. Atlas key carries every measurement input.
    private fun textTextureMeasured(text: String, sizePx: Float, maxWidthPx: Float,
                                    ellipsize: Int, wrap: Boolean, maxLines: Int,
                                    font: String): IntArray {
        val key = text + "|" + sizePx.toInt() + "|" + maxWidthPx.toInt() + "|" +
            ellipsize + "|" + wrap + "|" + maxLines + "|" + font
        atlas[key]?.let { return it }
        if (atlas.size > 64) deleteGlResources()
        val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        paint.color = Color.WHITE; paint.textSize = sizePx
        LaghuFonts.apply(paint, font)
        val lines = LaghuText.layout(paint, text, maxWidthPx, wrap, maxLines, ellipsize)
        val lineH = sizePx * 1.25f
        val measuredW = lines.maxOfOrNull { paint.measureText(it) } ?: 0f
        val w = minOf(atlasCapPx, maxOf(1, measuredW.toInt() + 4))
        val h = minOf(atlasCapPx, maxOf(1, (lineH * lines.size + sizePx * 0.3f).toInt()))
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val cv = Canvas(bmp)
        if (maxWidthPx > 0f) cv.clipRect(0f, 0f, minOf(maxWidthPx + 4f, w.toFloat()), h.toFloat())
        lines.forEachIndexed { i, line ->
            cv.drawText(line, 2f, sizePx + i * lineH, paint)
        }
        val ids = IntArray(1)
        android.opengl.GLES20.glGenTextures(1, ids, 0)
        android.opengl.GLES20.glBindTexture(android.opengl.GLES20.GL_TEXTURE_2D, ids[0])
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_MIN_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLES20.glTexParameteri(android.opengl.GLES20.GL_TEXTURE_2D,
            android.opengl.GLES20.GL_TEXTURE_MAG_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLUtils.texImage2D(android.opengl.GLES20.GL_TEXTURE_2D, 0, bmp, 0)
        bmp.recycle()
        val entry = intArrayOf(ids[0], w, h)
        atlas[key] = entry
        return entry
    }
    // ---- External frame (seam 0.1): OES texture + SurfaceTexture ----
    // Producer-agnostic: glue draws into the Surface; this view
    // samples it inside the GLES pipeline through a minimal CRT
    // chain (curvature barrel + scanlines + vignette, labelled
    // minimal — not a BedroomRenderer port). Render-on-change:
    // frame-available drives requestRender; continuous=true is the
    // declared exception and is named in stats.
    private val extLock = Any()
    @Volatile private var extSlot = 0
    @Volatile private var extProducerKind = 0
    @Volatile private var extContinuous = false
    @Volatile private var extFrameW = 640
    @Volatile private var extFrameH = 480
    @Volatile private var extHasFrame = false
    @Volatile private var extFramePending = false
    // True between a producer kind/slot switch and the GL thread
    // recreating the ext surface for the new producer (see
    // extSyncProducer): the old Surface must never be reused.
    @Volatile private var extProducerSurfaceStale = false
    @Volatile private var extFrames = 0L
    @Volatile private var extTimestampNs = 0L
    @Volatile private var extApertureW = 0
    @Volatile private var extApertureH = 0
    private var extAttachedKind = Int.MIN_VALUE
    private var extAttachedSlot = 0
    private var extTexId = 0
    private var extProg = 0
    private var extAPos = 0; private var extAUv = 0
    private var extUTex = 0; private var extUTexMatrix = 0
    private var extUCentre = 0; private var extUHalf = 0
    private var extUCoeff = 0; private var extUScan = 0; private var extUVig = 0
    @Volatile private var extSurfaceTexture: android.graphics.SurfaceTexture? = null
    @Volatile private var extSurface: android.view.Surface? = null
    private val extTransform = FloatArray(16)
    private val extDrawRing = DoubleArray(120)
    private var extDrawIdx = 0
    private var extDrawCount = 0
    private val extGridCols = 40
    private val extGridRows = 30
    private val extVertBuffer: java.nio.FloatBuffer =
        java.nio.ByteBuffer.allocateDirect(extGridCols * extGridRows * 6 * 4 * 4)
            .order(java.nio.ByteOrder.nativeOrder()).asFloatBuffer()
    private fun recordDrawMs(ms: Double) {
        lastDrawMs = ms
        synchronized(extDrawRing) {
            extDrawRing[extDrawIdx % extDrawRing.size] = ms
            extDrawIdx++
            if (extDrawCount < extDrawRing.size) extDrawCount++
        }
    }
    private fun extStatsText(): String {
        val copy: DoubleArray
        synchronized(extDrawRing) { copy = extDrawRing.copyOf(extDrawCount) }
        var avg = 0.0; var max = 0.0; var p95 = 0.0
        if (copy.isNotEmpty()) {
            var sum = 0.0
            for (v in copy) { sum += v; if (v > max) max = v }
            avg = sum / copy.size
            val sorted = copy.sortedArray()
            p95 = sorted[minOf(sorted.size - 1, (sorted.size * 95) / 100)]
        }
        fun fmt(v: Double) = String.format(java.util.Locale.US, "%.3f", v)
        return "extSlot=" + extSlot + " extProducer=" + extProducerKind +
            " extFrames=" + extFrames + " extTimestampNs=" + extTimestampNs +
            " extHasFrame=" + extHasFrame + " extContinuous=" + extContinuous +
            " extRenderMode=" + (if (extContinuous) "CONTINUOUSLY(declared)" else "WHEN_DIRTY(frame-available)") +
            " aperturePx=" + extApertureW + "x" + extApertureH +
            " framePx=" + extFrameW + "x" + extFrameH +
            " drawMsAvg=" + fmt(avg) + " drawMsMax=" + fmt(max) +
            " drawMsP95=" + fmt(p95) + " drawSamples=" + copy.size +
            " minimalCrt=curvature+scanlines+vignette(labelled-minimal)"
    }
    // Attach/detach glue to the current Surface. Surface creation
    // funnels here with nothing attached; hasFrame resets so a
    // producer switch never shows the previous producer's frame.
    // A kind/slot SWITCH never attaches to the existing Surface:
    // a Canvas producer's lockCanvas connects the BufferQueue as
    // NATIVE_WINDOW_API_CPU and nothing disconnects it while that
    // Surface lives, so a MediaCodec producer handed the same
    // Surface cannot connect as NATIVE_WINDOW_API_MEDIA
    // (BufferQueueProducer already-connected, -22) and queues no
    // frames at all — bench 0.1.1 switched pattern->video to a
    // black aperture with extHasFrame=false until background/
    // return recreated the surface and masked it. Instead the
    // switch detaches the old producer, marks the surface stale,
    // and the GL thread recreates SurfaceTexture+Surface (fresh
    // BufferQueue) in extRecreateIfProducerChanged before the new
    // producer attaches. Blank glass shows meanwhile.
    private fun extSyncProducer() {
        synchronized(extLock) {
            val surface = extSurface ?: return
            if (extProducerSurfaceStale) return
            if (extAttachedKind == extProducerKind && extAttachedSlot == extSlot) return
            if (extAttachedKind != Int.MIN_VALUE) {
                LaghuExtFrames.detach(extAttachedSlot)
                extAttachedKind = Int.MIN_VALUE
                extHasFrame = false
                extFramePending = false
                extProducerSurfaceStale = true
                requestRender()
                return
            }
            extHasFrame = false
            extFramePending = false
            extAttachedKind = extProducerKind
            extAttachedSlot = extSlot
            if (extProducerKind != 0) {
                LaghuExtFrames.attach(context, extSlot, extProducerKind, surface)
            }
        }
    }
    // GL thread, from onDrawFrame. A producer switch marked the
    // old surface stale (see extSyncProducer); recreate the whole
    // ext surface here, where the EGL context is current, and let
    // setupExtGl attach the new producer to the fresh Surface.
    private fun extRecreateIfProducerChanged() {
        if (!extProducerSurfaceStale) return
        if (extSurfaceTexture == null) return
        if (cmds.none { it.kind == "extframe" }) return
        setupExtGl(deleteOldGl = true)
    }
    private fun extReleaseSurface() {
        synchronized(extLock) {
            if (extAttachedKind != Int.MIN_VALUE) LaghuExtFrames.detach(extAttachedSlot)
            extAttachedKind = Int.MIN_VALUE
            extHasFrame = false
            extFramePending = false
            extProducerSurfaceStale = false
            try { extSurface?.release() } catch (e: Throwable) { }
            try { extSurfaceTexture?.release() } catch (e: Throwable) { }
            extSurface = null
            extSurfaceTexture = null
        }
    }
    override fun surfaceDestroyed(holder: android.view.SurfaceHolder) {
        // Detach the producer and release the SurfaceTexture before
        // the GL thread stops. Recreation does NOT reliably come
        // through onSurfaceCreated: preserveEGLContextOnPause keeps
        // the context across backgrounding, so on return neither
        // onSurfaceCreated nor (same size) onSurfaceChanged is
        // guaranteed — extRecoverIfNeeded on the draw/changed paths
        // is what re-registers a fresh surface. Bench 0.1.0 shipped
        // without it and returned to a black aperture on device.
        extReleaseSurface()
        super.surfaceDestroyed(holder)
    }
    // GL thread. Reaching draw/changed with no ext surface while an
    // extFrame command is live proves onSurfaceCreated did not run
    // since surfaceDestroyed released it — i.e. the EGL context was
    // preserved, so the old texture/program ids are still valid in
    // this context and safe to delete. A lost context takes the
    // onSurfaceCreated path instead, which recreates first and
    // makes this a no-op. Producer kind is whatever state last
    // set, so switch-after-return, video, and none all land right.
    private fun extRecoverIfNeeded() {
        if (extSurfaceTexture != null) return
        if (cmds.none { it.kind == "extframe" }) return
        setupExtGl(deleteOldGl = true)
    }
    // GL thread, from onSurfaceCreated (also the context-loss path:
    // a recreated context gets a new OES texture, a new
    // SurfaceTexture, and the producer re-attaches to its Surface)
    // and from extRecoverIfNeeded (preserved-context return).
    private fun setupExtGl(deleteOldGl: Boolean = false) {
        if (deleteOldGl) {
            if (extProg != 0) android.opengl.GLES20.glDeleteProgram(extProg)
            if (extTexId != 0) android.opengl.GLES20.glDeleteTextures(1, intArrayOf(extTexId), 0)
            extProg = 0; extTexId = 0
        }
        extReleaseSurface()
        val ids = IntArray(1)
        android.opengl.GLES20.glGenTextures(1, ids, 0)
        extTexId = ids[0]
        // GL_TEXTURE_EXTERNAL_OES = 0x8D65 (GLES11Ext).
        android.opengl.GLES20.glBindTexture(0x8D65, extTexId)
        android.opengl.GLES20.glTexParameteri(0x8D65,
            android.opengl.GLES20.GL_TEXTURE_MIN_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLES20.glTexParameteri(0x8D65,
            android.opengl.GLES20.GL_TEXTURE_MAG_FILTER, android.opengl.GLES20.GL_LINEAR)
        android.opengl.GLES20.glTexParameteri(0x8D65,
            android.opengl.GLES20.GL_TEXTURE_WRAP_S, android.opengl.GLES20.GL_CLAMP_TO_EDGE)
        android.opengl.GLES20.glTexParameteri(0x8D65,
            android.opengl.GLES20.GL_TEXTURE_WRAP_T, android.opengl.GLES20.GL_CLAMP_TO_EDGE)
        val vs = compile(android.opengl.GLES20.GL_VERTEX_SHADER,
            "attribute vec2 aLocal; attribute vec2 aUv;" +
            "uniform mat4 uTexMatrix; uniform vec2 uCentre; uniform vec2 uHalf;" +
            "uniform float uCoeff; varying mediump vec2 vUv; varying mediump vec2 vLocal;" +
            // Cylindrical Trinitron warp (original BedroomRenderer
            // 0.2.36): inverse warp in UV, edges/corners exact,
            // centre magnified; ax=curv*0.26, ay=curv*0.20,
            // cross terms 0.35/0.28. Position stays the aperture
            // rect (no spherical barrel shrink/black corners).
            "void main(){ float ax = uCoeff * 0.26; float ay = uCoeff * 0.20;" +
            " vec2 warped = vec2(aLocal.x * (1.0 - ax * (1.0 - aLocal.x * aLocal.x) * (1.0 - 0.35 * aLocal.y * aLocal.y))," +
            " aLocal.y * (1.0 - ay * (1.0 - aLocal.y * aLocal.y) * (1.0 - 0.28 * aLocal.x * aLocal.x)));" +
            " gl_Position = vec4(uCentre + aLocal * uHalf, 0.0, 1.0);" +
            " vec2 uvC = aUv - 0.5; vec2 ratio = vec2(abs(aLocal.x) > 0.001 ? warped.x / aLocal.x : 1.0 - ax, abs(aLocal.y) > 0.001 ? warped.y / aLocal.y : 1.0 - ay); vec2 uvW = uvC * ratio;" +
            " vUv = (uTexMatrix * vec4(uvW + 0.5, 0.0, 1.0)).xy; vLocal = aLocal; }")
        val fs = compile(android.opengl.GLES20.GL_FRAGMENT_SHADER,
            "#extension GL_OES_EGL_image_external : require\n" +
            "precision mediump float; varying mediump vec2 vUv; varying mediump vec2 vLocal;" +
            "uniform samplerExternalOES uTex; uniform float uScan; uniform float uVig;" +
            "void main(){ vec4 c = texture2D(uTex, vUv);" +
            " float scan = 0.72 + 0.28 * step(1.0, mod(gl_FragCoord.y, 3.0));" +
            " c.rgb *= mix(1.0, scan, uScan);" +
            " vec2 q = vLocal * 0.5;" +
            " c.rgb *= 1.0 - uVig * 0.55 * dot(q, q) * 2.0;" +
            " gl_FragColor = vec4(c.rgb, 1.0); }")
        extProg = 0
        if (vs != 0 && fs != 0) {
            val p = android.opengl.GLES20.glCreateProgram()
            android.opengl.GLES20.glAttachShader(p, vs)
            android.opengl.GLES20.glAttachShader(p, fs)
            android.opengl.GLES20.glLinkProgram(p)
            val ok = IntArray(1)
            android.opengl.GLES20.glGetProgramiv(p, android.opengl.GLES20.GL_LINK_STATUS, ok, 0)
            if (ok[0] != 0) {
                extProg = p
                extAPos = android.opengl.GLES20.glGetAttribLocation(p, "aLocal")
                extAUv = android.opengl.GLES20.glGetAttribLocation(p, "aUv")
                extUTex = android.opengl.GLES20.glGetUniformLocation(p, "uTex")
                extUTexMatrix = android.opengl.GLES20.glGetUniformLocation(p, "uTexMatrix")
                extUCentre = android.opengl.GLES20.glGetUniformLocation(p, "uCentre")
                extUHalf = android.opengl.GLES20.glGetUniformLocation(p, "uHalf")
                extUCoeff = android.opengl.GLES20.glGetUniformLocation(p, "uCoeff")
                extUScan = android.opengl.GLES20.glGetUniformLocation(p, "uScan")
                extUVig = android.opengl.GLES20.glGetUniformLocation(p, "uVig")
            } else {
                gpuError = "extLink:" + android.opengl.GLES20.glGetProgramInfoLog(p).take(120).replace(' ', '_')
            }
        }
        val st = android.graphics.SurfaceTexture(extTexId)
        st.setDefaultBufferSize(maxOf(extFrameW, 1), maxOf(extFrameH, 1))
        st.setOnFrameAvailableListener({
            // A replaced SurfaceTexture (producer switch, recovery)
            // can still deliver a late callback; only the current
            // one may mark a frame pending.
            if (st === extSurfaceTexture) {
                extFramePending = true
                requestRender()
            }
        }, android.os.Handler(android.os.Looper.getMainLooper()))
        synchronized(extLock) {
            extSurfaceTexture = st
            extSurface = android.view.Surface(st)
            extAttachedKind = Int.MIN_VALUE
            extHasFrame = false
            extFramePending = false
            extProducerSurfaceStale = false
        }
        extSyncProducer()
    }
    // Draw the latched external frame into the aperture quad.
    // Returns false when there is nothing honest to show (no
    // producer, no frame yet, shader failed): caller draws blank
    // dark glass instead of a stale texture.
    private fun drawExtOes(c: Cmd): Boolean {
        val st = extSurfaceTexture ?: return false
        if (extProg == 0 || c.nums[1].toInt() == 0) return false
        // Never ghost: while a producer switch is stale or the
        // attached kind is not the commanded kind, blank glass.
        if (extProducerSurfaceStale) return false
        if (extAttachedKind != c.nums[1].toInt()) return false
        if (extFramePending) {
            try {
                st.updateTexImage()
                extTimestampNs = st.timestamp
                extFrames++
                extHasFrame = true
            } catch (e: Throwable) {
                gpuError = "updateTexImage:" + e.javaClass.simpleName
            }
            extFramePending = false
        }
        if (!extHasFrame) return false
        st.getTransformMatrix(extTransform)
        val x = c.nums[2]; val y = c.nums[3]; val w = c.nums[4]; val h = c.nums[5]
        val frameW = maxOf(c.nums[6], 1.0); val frameH = maxOf(c.nums[7], 1.0)
        val crop = c.nums[8].coerceIn(0.0, 0.9)
        val scan = c.nums[9].coerceIn(0.0, 1.0)
        val curv = c.nums[10].coerceIn(0.0, 1.0)
        val vig = c.nums[11].coerceIn(0.0, 1.0)
        extApertureW = (w * gScale()).toInt()
        extApertureH = (h * gScale()).toInt()
        // Cover-scale UV: aperture aspect vs frame aspect, crop
        // zooms toward the centre; the picture is never stretched.
        val apertureAspect = if (h > 0.0) w / h else 1.0
        val frameAspect = frameW / frameH
        var uScale = 1.0; var vScale = 1.0
        if (frameAspect > apertureAspect) uScale = apertureAspect / frameAspect
        else vScale = frameAspect / apertureAspect
        uScale *= (1.0 - crop); vScale *= (1.0 - crop)
        val u0 = 0.5 - uScale / 2.0; val u1 = 0.5 + uScale / 2.0
        val vTop = 0.5 + vScale / 2.0; val vBot = 0.5 - vScale / 2.0
        val buf = extVertBuffer
        buf.clear()
        fun vert(lx: Double, ly: Double, u: Double, v: Double) {
            buf.put(lx.toFloat()); buf.put(ly.toFloat())
            buf.put(u.toFloat()); buf.put(v.toFloat())
        }
        for (row in 0 until extGridRows) {
            val fy0 = row.toDouble() / extGridRows
            val fy1 = (row + 1).toDouble() / extGridRows
            val ly0 = 1.0 - 2.0 * fy0; val ly1 = 1.0 - 2.0 * fy1
            val vv0 = vTop + (vBot - vTop) * fy0
            val vv1 = vTop + (vBot - vTop) * fy1
            for (col in 0 until extGridCols) {
                val fx0 = col.toDouble() / extGridCols
                val fx1 = (col + 1).toDouble() / extGridCols
                val lx0 = -1.0 + 2.0 * fx0; val lx1 = -1.0 + 2.0 * fx1
                val uu0 = u0 + (u1 - u0) * fx0
                val uu1 = u0 + (u1 - u0) * fx1
                vert(lx0, ly0, uu0, vv0); vert(lx1, ly0, uu1, vv0); vert(lx0, ly1, uu0, vv1)
                vert(lx1, ly0, uu1, vv0); vert(lx1, ly1, uu1, vv1); vert(lx0, ly1, uu0, vv1)
            }
        }
        buf.flip()
        android.opengl.GLES20.glUseProgram(extProg)
        android.opengl.GLES20.glActiveTexture(android.opengl.GLES20.GL_TEXTURE0)
        android.opengl.GLES20.glBindTexture(0x8D65, extTexId)
        android.opengl.GLES20.glUniform1i(extUTex, 0)
        android.opengl.GLES20.glUniformMatrix4fv(extUTexMatrix, 1, false, extTransform, 0)
        val cx = (ndcX(x) + ndcX(x + w)) / 2.0f
        val cy = (ndcY(y) + ndcY(y + h)) / 2.0f
        val hx = (ndcX(x + w) - ndcX(x)) / 2.0f
        val hy = (ndcY(y) - ndcY(y + h)) / 2.0f
        android.opengl.GLES20.glUniform2f(extUCentre, cx, cy)
        android.opengl.GLES20.glUniform2f(extUHalf, hx, hy)
        android.opengl.GLES20.glUniform1f(extUCoeff, curv.toFloat())
        android.opengl.GLES20.glUniform1f(extUScan, scan.toFloat())
        android.opengl.GLES20.glUniform1f(extUVig, vig.toFloat())
        buf.position(0)
        android.opengl.GLES20.glVertexAttribPointer(extAPos, 2, android.opengl.GLES20.GL_FLOAT, false, 16, buf)
        android.opengl.GLES20.glEnableVertexAttribArray(extAPos)
        buf.position(2)
        android.opengl.GLES20.glVertexAttribPointer(extAUv, 2, android.opengl.GLES20.GL_FLOAT, false, 16, buf)
        android.opengl.GLES20.glEnableVertexAttribArray(extAUv)
        android.opengl.GLES20.glDrawArrays(android.opengl.GLES20.GL_TRIANGLES, 0,
            extGridCols * extGridRows * 6)
        android.opengl.GLES20.glDisableVertexAttribArray(extAPos)
        android.opengl.GLES20.glDisableVertexAttribArray(extAUv)
        // Restore the display-list program for following commands.
        android.opengl.GLES20.glUseProgram(prog)
        android.opengl.GLES20.glUniform1f(uCrt, crtFlags.toFloat())
        android.opengl.GLES20.glUniform2f(uRes, surfW.toFloat(), surfH.toFloat())
        android.opengl.GLES20.glUniform1i(uTex, 0)
        return true
    }
    override fun onDrawFrame(gl: javax.microedition.khronos.opengles.GL10?) {
        val t0 = System.nanoTime()
        android.opengl.GLES20.glClearColor(0f, 0f, 0f, 1f)
        // 0.25.2 black-canvas fix: GLSurfaceView is double-buffered and
        // back-buffer contents are undefined after swap, so scissored
        // partial redraw showed black outside the damage rect once
        // auto-animation ticked every vsync. Damage stays a measured
        // statistic; every frame redraws the full display list.
        android.opengl.GLES20.glDisable(android.opengl.GLES20.GL_SCISSOR_TEST)
        android.opengl.GLES20.glClear(android.opengl.GLES20.GL_COLOR_BUFFER_BIT)
        if (!gpuOk || prog == 0) { drawFrames++; return }
        extRecoverIfNeeded()
        extRecreateIfProducerChanged()
        android.opengl.GLES20.glUseProgram(prog)
        android.opengl.GLES20.glEnable(android.opengl.GLES20.GL_BLEND)
        android.opengl.GLES20.glBlendFunc(android.opengl.GLES20.GL_SRC_ALPHA,
            android.opengl.GLES20.GL_ONE_MINUS_SRC_ALPHA)
        android.opengl.GLES20.glUniform1f(uCrt, crtFlags.toFloat())
        android.opengl.GLES20.glUniform2f(uRes, surfW.toFloat(), surfH.toFloat())
        android.opengl.GLES20.glUniform1i(uTex, 0)
        // Interleaved vertex stream: x,y,r,g,b,a,u,v (8 floats).
        val verts = ArrayList<Float>(4096)
        // Clipped parallax layer state (0.30.0 F1): dy translates
        // layer children; glScissor clips to the canvas bounds.
        var layerDy = 0.0
        fun v(x: Double, y: Double, col: FloatArray, u: Float = 0f, vv: Float = 0f) {
            if (verts.size / 8 >= vertexCap) return
            verts.add(ndcX(x)); verts.add(ndcY(y + layerDy))
            verts.add(col[0]); verts.add(col[1]); verts.add(col[2]); verts.add(col[3])
            verts.add(u); verts.add(vv)
        }
        fun quad(x0: Double, y0: Double, x1: Double, y1: Double,
                 cTop: FloatArray, cBot: FloatArray) {
            v(x0, y0, cTop); v(x1, y0, cTop); v(x0, y1, cBot)
            v(x1, y0, cTop); v(x1, y1, cBot); v(x0, y1, cBot)
        }
        fun flush(texMode: Int, texId: Int = 0) {
            if (verts.isEmpty()) return
            val arr = FloatArray(verts.size) { verts[it] }
            val buf = java.nio.ByteBuffer.allocateDirect(arr.size * 4)
                .order(java.nio.ByteOrder.nativeOrder()).asFloatBuffer()
            buf.put(arr); buf.position(0)
            android.opengl.GLES20.glUniform1f(uUseTex, texMode.toFloat())
            if (texMode != 0) {
                android.opengl.GLES20.glActiveTexture(android.opengl.GLES20.GL_TEXTURE0)
                android.opengl.GLES20.glBindTexture(android.opengl.GLES20.GL_TEXTURE_2D, texId)
            }
            buf.position(0)
            android.opengl.GLES20.glVertexAttribPointer(aPos, 2, android.opengl.GLES20.GL_FLOAT, false, 32, buf)
            android.opengl.GLES20.glEnableVertexAttribArray(aPos)
            buf.position(2)
            android.opengl.GLES20.glVertexAttribPointer(aCol, 4, android.opengl.GLES20.GL_FLOAT, false, 32, buf)
            android.opengl.GLES20.glEnableVertexAttribArray(aCol)
            buf.position(6)
            android.opengl.GLES20.glVertexAttribPointer(aUv, 2, android.opengl.GLES20.GL_FLOAT, false, 32, buf)
            android.opengl.GLES20.glEnableVertexAttribArray(aUv)
            android.opengl.GLES20.glDrawArrays(android.opengl.GLES20.GL_TRIANGLES, 0, arr.size / 8)
            verts.clear()
        }
        for (c in cmds) {
            val col = colorOf(c.color)
            val col2 = if (c.gradient) colorOf(c.color2) else col
            when (c.kind) {
                "layer" -> {
                    flush(0)
                    layerDy = -c.nums[1] * c.nums[0]
                    val scX = ((surfW - 360.0 * gScale()) / 2.0).toInt().coerceAtLeast(0)
                    val scY = ((surfH - logicalHeight * gScale()) / 2.0).toInt().coerceAtLeast(0)
                    android.opengl.GLES20.glEnable(android.opengl.GLES20.GL_SCISSOR_TEST)
                    android.opengl.GLES20.glScissor(scX, scY,
                        (360.0 * gScale()).toInt().coerceAtMost(surfW),
                        (logicalHeight * gScale()).toInt().coerceAtMost(surfH))
                }
                "endlayer" -> {
                    flush(0)
                    layerDy = 0.0
                    android.opengl.GLES20.glDisable(android.opengl.GLES20.GL_SCISSOR_TEST)
                }
                "rect" -> {
                    val x = c.nums[0]; val y = c.nums[1]; val w = c.nums[2]; val h = c.nums[3]
                    if (c.stroke) {
                        val t = 1.5
                        quad(x, y, x + w, y + t, col, col); quad(x, y + h - t, x + w, y + h, col, col)
                        quad(x, y, x + t, y + h, col, col); quad(x + w - t, y, x + w, y + h, col, col)
                    } else quad(x, y, x + w, y + h, col, col2)
                }
                "circle" -> {
                    val cx = c.nums[0]; val cy = c.nums[1]; val r = c.nums[2]
                    val seg = 40
                    if (c.stroke) {
                        val inner = maxOf(0.0, r - 1.5)
                        for (i in 0 until seg) {
                            val a0 = i * 2.0 * Math.PI / seg; val a1 = (i + 1) * 2.0 * Math.PI / seg
                            v(cx + r * Math.cos(a0), cy + r * Math.sin(a0), col)
                            v(cx + r * Math.cos(a1), cy + r * Math.sin(a1), col)
                            v(cx + inner * Math.cos(a0), cy + inner * Math.sin(a0), col)
                            v(cx + r * Math.cos(a1), cy + r * Math.sin(a1), col)
                            v(cx + inner * Math.cos(a1), cy + inner * Math.sin(a1), col)
                            v(cx + inner * Math.cos(a0), cy + inner * Math.sin(a0), col)
                        }
                    } else for (i in 0 until seg) {
                        val a0 = i * 2.0 * Math.PI / seg; val a1 = (i + 1) * 2.0 * Math.PI / seg
                        v(cx, cy, col)
                        v(cx + r * Math.cos(a0), cy + r * Math.sin(a0), col2)
                        v(cx + r * Math.cos(a1), cy + r * Math.sin(a1), col2)
                    }
                }
                "line" -> {
                    val x0 = c.nums[0]; val y0 = c.nums[1]; val x1 = c.nums[2]; val y1 = c.nums[3]
                    val wdt = maxOf(0.5, c.nums[4]) / 2.0
                    val dx = x1 - x0; val dy = y1 - y0
                    val len = maxOf(0.001, Math.hypot(dx, dy))
                    val px = -dy / len * wdt; val py = dx / len * wdt
                    v(x0 + px, y0 + py, col); v(x1 + px, y1 + py, col); v(x0 - px, y0 - py, col)
                    v(x1 + px, y1 + py, col); v(x1 - px, y1 - py, col); v(x0 - px, y0 - py, col)
                }
                "text" -> {
                    flush(0)
                    val sizePx = (c.nums[2] * gScale()).toFloat().coerceAtLeast(8f)
                    val tex = textTexture(c.text, sizePx)
                    val wLogical = tex[1].toDouble() / gScale()
                    val hLogical = tex[2].toDouble() / gScale()
                    val x = c.nums[0]; val yTop = c.nums[1] - c.nums[2]
                    v(x, yTop, col, 0f, 0f); v(x + wLogical, yTop, col, 1f, 0f)
                    v(x, yTop + hLogical, col, 0f, 1f)
                    v(x + wLogical, yTop, col, 1f, 0f); v(x + wLogical, yTop + hLogical, col, 1f, 1f)
                    v(x, yTop + hLogical, col, 0f, 1f)
                    flush(1, tex[0])
                }
                "image" -> {
                    flush(0)
                    val texId = assetTexture(c.text)
                    if (texId != 0) {
                        val white = floatArrayOf(1f, 1f, 1f, 1f)
                        val x0 = c.nums[0]; val y0 = c.nums[1]
                        val x1 = x0 + c.nums[2]; val y1 = y0 + c.nums[3]
                        v(x0, y0, white, 0f, 0f); v(x1, y0, white, 1f, 0f)
                        v(x0, y1, white, 0f, 1f)
                        v(x1, y0, white, 1f, 0f); v(x1, y1, white, 1f, 1f)
                        v(x0, y1, white, 0f, 1f)
                        flush(2, texId)
                    }
                }
                "mtext" -> {
                    flush(0)
                    val fontScale = if (c.nums[7] > 0.5)
                        resources.configuration.fontScale.toDouble() else 1.0
                    val sizePx = (c.nums[2] * gScale() * fontScale).toFloat().coerceAtLeast(8f)
                    val maxWPx = (c.nums[3] * gScale()).toFloat()
                    val tex = textTextureMeasured(c.text, sizePx, maxWPx,
                        c.nums[4].toInt(), c.nums[5] > 0.5, c.nums[6].toInt(), c.font)
                    val wLogical = tex[1].toDouble() / gScale()
                    val hLogical = tex[2].toDouble() / gScale()
                    val alignOff = when (c.nums[8].toInt()) {
                        1 -> maxOf(0.0, (c.nums[3] - wLogical) / 2.0)
                        2 -> maxOf(0.0, c.nums[3] - wLogical)
                        else -> 0.0
                    }
                    val x = c.nums[0] + alignOff
                    val yTop = c.nums[1] - c.nums[2] * fontScale
                    if (c.bg != "-") {
                        val bgCol = colorOf(c.bg)
                        quad(c.nums[0], yTop, c.nums[0] + maxOf(c.nums[3], wLogical),
                             yTop + hLogical, bgCol, bgCol)
                        flush(0)
                    }
                    v(x, yTop, col, 0f, 0f); v(x + wLogical, yTop, col, 1f, 0f)
                    v(x, yTop + hLogical, col, 0f, 1f)
                    v(x + wLogical, yTop, col, 1f, 0f); v(x + wLogical, yTop + hLogical, col, 1f, 1f)
                    v(x, yTop + hLogical, col, 0f, 1f)
                    flush(1, tex[0])
                }
                "extframe" -> {
                    flush(0)
                    extApertureW = (c.nums[4] * gScale()).toInt()
                    extApertureH = (c.nums[5] * gScale()).toInt()
                    if (!drawExtOes(c)) {
                        // Blank dark glass: no producer or no frame
                        // yet — never a stale texture.
                        val glass = floatArrayOf(16/255f, 20/255f, 24/255f, 1f)
                        quad(c.nums[2], c.nums[3], c.nums[2] + c.nums[4],
                             c.nums[3] + c.nums[5], glass, glass)
                        flush(0)
                    }
                }
                else -> {}
            }
        }
        flush(0)
        drawFrames++
        recordDrawMs((System.nanoTime() - t0) / 1_000_000.0)
    }
}


class LaghuHwuiCanvasView(context: Context, private val logicalHeight: Double = 220.0, private val cover: Boolean = false, private val onDamage: (Double) -> Unit) : View(context) {
    fun stats(): String = "renderer=AndroidCanvasHWUI(fallback) poolReused=" + poolReused + " poolAllocated=" + poolAllocated
    var commandsString: String = ""
        private set
    // Pooled display list (0.20.0): Cmd objects, dirty Rect and
    // gradient shaders are reused frame to frame; counters prove
    // reuse, trim() releases the pool deterministically.
    private class Cmd(var kind: String = "", val nums: DoubleArray = DoubleArray(16),
                      var color: String = "", var color2: String = "",
                      var gradient: Boolean = false, var stroke: Boolean = false,
                      var text: String = "", var font: String = "-",
                      var bg: String = "-")
    private val cmdPool = ArrayList<Cmd>()
    private var cmds: List<Cmd> = emptyList()
    private var cmdLines: List<String> = emptyList()
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val dirtyRect = Rect()
    private val gradientCache = HashMap<String, LinearGradient>()
    var poolReused = 0; var poolAllocated = 0
    fun trimPool(): String {
        val pooled = cmdPool.size; val grads = gradientCache.size
        cmdPool.clear(); gradientCache.clear()
        return "canvasPoolTrimmed=" + pooled + " gradientsTrimmed=" + grads +
            " poolReused=" + poolReused + " poolAllocated=" + poolAllocated
    }
    private fun obtainCmd(): Cmd =
        if (cmdPool.isNotEmpty()) { poolReused++; cmdPool.removeAt(cmdPool.size - 1) }
        else { poolAllocated++; Cmd() }

    fun setCommands(encoded: String, initial: Boolean) {
        val lines = encoded.lines().filter { it.isNotEmpty() }
        val parsed = lines.mapNotNull { parse(it) }
        for (c in cmds) if (cmdPool.size < 256) cmdPool.add(c)
        val old = cmds
        val oldLines = cmdLines
        commandsString = encoded
        cmds = parsed
        cmdLines = lines
        if (initial || old.isEmpty() || width == 0 || height == 0) { invalidate(); return }
        var dirty: Rect? = null
        val n = maxOf(old.size, parsed.size)
        for (i in 0 until n) {
            // Diff encoded lines: data-class equality on DoubleArray
            // would be reference equality and mark everything dirty.
            if (oldLines.getOrNull(i) == lines.getOrNull(i)) continue
            val a = old.getOrNull(i); val b = parsed.getOrNull(i)
            for (c in listOfNotNull(a, b)) {
                val r = boundsPx(c)
                dirty = if (dirty == null) r else Rect(minOf(dirty.left, r.left), minOf(dirty.top, r.top),
                                                       maxOf(dirty.right, r.right), maxOf(dirty.bottom, r.bottom))
            }
        }
        if (dirty == null) return
        val areaPct = dirty.width().toDouble() * dirty.height().toDouble() /
            (width.toDouble() * height.toDouble()) * 100.0
        onDamage(minOf(areaPct, 100.0))
        invalidate(dirty)
    }

    private fun parse(line: String): Cmd? {
        val p = line.split("\t")
        fun d(i: Int) = p.getOrNull(i)?.toDoubleOrNull() ?: 0.0
        val c = obtainCmd()
        when (p[0]) {
            "rect" -> { c.kind = "rect"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4)
                c.color = p.getOrElse(5) { "teal" }; c.color2 = p.getOrElse(6) { "navy" }
                c.gradient = p.getOrNull(7) == "1"; c.stroke = p.getOrNull(8) == "1"; c.text = "" }
            "circle" -> { c.kind = "circle"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "teal" }; c.color2 = p.getOrElse(5) { "navy" }
                c.gradient = p.getOrNull(6) == "1"; c.stroke = p.getOrNull(7) == "1"; c.text = "" }
            "line" -> { c.kind = "line"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4); c.nums[4]=d(6)
                c.color = p.getOrElse(5) { "white" }; c.color2 = ""; c.gradient = false; c.stroke = false; c.text = "" }
            "text" -> { c.kind = "text"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "white" }; c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.drop(5).joinToString("\t") }
            "mtext" -> { c.kind = "mtext"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3)
                c.color = p.getOrElse(4) { "white" }; c.nums[3]=d(5); c.nums[4]=d(6)
                c.nums[5]=d(7); c.nums[6]=d(8); c.font = p.getOrElse(9) { "-" }
                c.nums[7]=d(10); c.nums[8]=d(11); c.bg = p.getOrElse(12) { "-" }
                c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.drop(13).joinToString("\t") }
            "layer" -> { c.kind = "layer"; c.nums[0]=d(1); c.nums[1]=d(2); c.color=""; c.text="" }
            "endlayer" -> { c.kind = "endlayer"; c.color=""; c.text="" }
            "image" -> { c.kind = "image"; c.nums[0]=d(1); c.nums[1]=d(2); c.nums[2]=d(3); c.nums[3]=d(4)
                c.color = ""; c.color2 = ""; c.gradient = false; c.stroke = false
                c.text = p.getOrElse(5) { "" } }
            "extframe" -> { c.kind = "extframe"
                for (i in 0..12) c.nums[i] = d(i + 1)
                c.color = ""; c.text = "" }
            else -> { cmdPool.add(c); return null }
        }
        return c
    }
    private fun gradient(l: Float, t: Float, r: Float, b: Float, c1: String, c2: String): LinearGradient {
        val key = c1 + "|" + c2 + "|" + l.toInt() + "," + t.toInt() + "," + r.toInt() + "," + b.toInt()
        return gradientCache.getOrPut(key) {
            LinearGradient(l, t, r, b, colorOf(c1), colorOf(c2), Shader.TileMode.CLAMP) }
    }

    // Logical 360 x logicalHeight space, uniform scale, centred.
    private fun sScale() = if (cover) maxOf(width / 360.0, height / logicalHeight) else minOf(width / 360.0, height / logicalHeight)
    private fun sx(x: Double) = ((width - 360.0 * sScale()) / 2.0 + x * sScale()).toFloat()
    private fun sy(y: Double) = ((height - logicalHeight * sScale()) / 2.0 + y * sScale()).toFloat()

    private fun boundsPx(c: Cmd): Rect {
        val pad = 4
        val r = when (c.kind) {
            "rect" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1]).toInt(),
                           sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[3]).toInt())
            "circle" -> Rect(sx(c.nums[0] - c.nums[2]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                             sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[2]).toInt())
            "line" -> Rect(minOf(sx(c.nums[0]), sx(c.nums[2])).toInt(), minOf(sy(c.nums[1]), sy(c.nums[3])).toInt(),
                           maxOf(sx(c.nums[0]), sx(c.nums[2])).toInt(), maxOf(sy(c.nums[1]), sy(c.nums[3])).toInt())
            "image" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1]).toInt(),
                            sx(c.nums[0] + c.nums[2]).toInt(), sy(c.nums[1] + c.nums[3]).toInt())
            "extframe" -> Rect(sx(c.nums[2]).toInt(), sy(c.nums[3]).toInt(),
                               sx(c.nums[2] + c.nums[4]).toInt(), sy(c.nums[3] + c.nums[5]).toInt())
            "mtext" -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                         sx(c.nums[0] + maxOf(c.nums[3], c.text.length * c.nums[2] * 0.7)).toInt(),
                         sy(c.nums[1] + c.nums[2] * maxOf(1.0, c.nums[6])).toInt())
            "layer", "endlayer" -> Rect(0, 0, width, height)
            else -> Rect(sx(c.nums[0]).toInt(), sy(c.nums[1] - c.nums[2]).toInt(),
                         sx(c.nums[0] + c.text.length * c.nums[2] * 0.7).toInt(), sy(c.nums[1]).toInt())
        }
        r.inset(-pad, -pad)
        r.left = maxOf(r.left, 0); r.top = maxOf(r.top, 0)
        r.right = minOf(r.right, width); r.bottom = minOf(r.bottom, height)
        return r
    }

    private fun colorOf(name: String): Int = when (name) {
        "navy" -> Color.rgb(10, 25, 47); "teal" -> Color.rgb(0, 128, 128)
        "green" -> Color.rgb(80, 220, 120); "darkgreen" -> Color.rgb(60, 160, 90)
        "amber" -> Color.rgb(240, 200, 60); "red" -> Color.rgb(220, 80, 80)
        "blue" -> Color.rgb(80, 140, 240); "purple" -> Color.rgb(150, 100, 220)
        "white" -> Color.WHITE; "black" -> Color.BLACK
        "gray" -> Color.rgb(140, 140, 140); "orange" -> Color.rgb(240, 140, 60)
        "pink" -> Color.rgb(240, 120, 180); "cyan" -> Color.rgb(80, 220, 220)
        else -> try { Color.parseColor(if (name.startsWith("#")) name else "#$name") }
            catch (e: Exception) { Color.rgb(0, 128, 128) }
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        var layerDy = 0.0
        var layerSaved = false
        for (c in cmds) {
            paint.shader = null
            paint.color = colorOf(c.color)
            paint.style = if (c.stroke) Paint.Style.STROKE else Paint.Style.FILL
            paint.strokeWidth = 2f * resources.displayMetrics.density
            when (c.kind) {
                "layer" -> {
                    // Clipped parallax layer (0.30.0 F1).
                    canvas.save(); layerSaved = true
                    canvas.clipRect(sx(0.0), sy(0.0), sx(360.0), sy(logicalHeight))
                    layerDy = -c.nums[1] * c.nums[0]
                }
                "endlayer" -> {
                    if (layerSaved) { canvas.restore(); layerSaved = false }
                    layerDy = 0.0
                }
                "rect" -> {
                    val l = sx(c.nums[0]); val t = sy(c.nums[1] + layerDy)
                    val r = sx(c.nums[0] + c.nums[2]); val b = sy(c.nums[1] + c.nums[3] + layerDy)
                    if (c.gradient) paint.shader = gradient(l, t, r, b, c.color, c.color2)
                    canvas.drawRect(l, t, r, b, paint)
                }
                "circle" -> {
                    val cx = sx(c.nums[0]); val cy = sy(c.nums[1] + layerDy); val rad = (c.nums[2] * sScale()).toFloat()
                    if (c.gradient) paint.shader = gradient(cx - rad, cy - rad, cx + rad, cy + rad, c.color, c.color2)
                    canvas.drawCircle(cx, cy, rad, paint)
                }
                "line" -> {
                    paint.style = Paint.Style.STROKE
                    paint.strokeWidth = c.nums[4].toFloat() * resources.displayMetrics.density
                    canvas.drawLine(sx(c.nums[0]), sy(c.nums[1] + layerDy), sx(c.nums[2]), sy(c.nums[3] + layerDy), paint)
                }
                "text" -> {
                    paint.style = Paint.Style.FILL
                    paint.textSize = (c.nums[2] * sScale()).toFloat()
                    LaghuFonts.apply(paint, "-")
                    canvas.drawText(c.text, sx(c.nums[0]), sy(c.nums[1] + layerDy), paint)
                }
                "mtext" -> {
                    // Measured text (0.30.0 F2/F3): font role +
                    // system font scale, ellipsize/wrap to maxWidth,
                    // clipped to the measured rect.
                    paint.style = Paint.Style.FILL
                    val fontScale = if (c.nums[7] > 0.5)
                        resources.configuration.fontScale.toDouble() else 1.0
                    paint.textSize = (c.nums[2] * sScale() * fontScale).toFloat()
                    LaghuFonts.apply(paint, c.font)
                    val maxWPx = (c.nums[3] * sScale()).toFloat()
                    val lines = LaghuText.layout(paint, c.text, maxWPx,
                        c.nums[5] > 0.5, c.nums[6].toInt(), c.nums[4].toInt())
                    val lineH = paint.textSize * 1.25f
                    val x0 = sx(c.nums[0])
                    val baseY = sy(c.nums[1] + layerDy)
                    canvas.save()
                    if (maxWPx > 0f) canvas.clipRect(x0, baseY - paint.textSize,
                        x0 + maxWPx, baseY + lineH * maxOf(0, lines.size - 1) + paint.textSize * 0.3f)
                    if (c.bg != "-") {
                        val fg = paint.color
                        paint.color = colorOf(c.bg)
                        canvas.drawRect(x0, baseY - paint.textSize,
                            x0 + maxOf(maxWPx, lines.maxOfOrNull { paint.measureText(it) } ?: 0f),
                            baseY + lineH * maxOf(0, lines.size - 1) + paint.textSize * 0.3f, paint)
                        paint.color = fg
                    }
                    lines.forEachIndexed { i, line ->
                        val w = paint.measureText(line)
                        val alignOff = when (c.nums[8].toInt()) {
                            1 -> maxOf(0f, (maxWPx - w) / 2f)
                            2 -> maxOf(0f, maxWPx - w)
                            else -> 0f
                        }
                        canvas.drawText(line, x0 + alignOff, baseY + i * lineH, paint)
                    }
                    canvas.restore()
                    LaghuFonts.apply(paint, "-")
                }
                "image" -> {
                    val bmp = try {
                        context.assets.open(c.text).use { android.graphics.BitmapFactory.decodeStream(it) }
                    } catch (e: Throwable) { null }
                    if (bmp != null) {
                        canvas.drawBitmap(bmp, null,
                            android.graphics.RectF(sx(c.nums[0]), sy(c.nums[1]),
                                sx(c.nums[0] + c.nums[2]), sy(c.nums[1] + c.nums[3])), paint)
                        bmp.recycle()
                    }
                }
                "extframe" -> {
                    // HWUI fallback has no OES pipeline: blank dark
                    // glass, labelled (gpu renderer composites).
                    paint.style = Paint.Style.FILL
                    paint.color = Color.rgb(16, 20, 24)
                    canvas.drawRect(sx(c.nums[2]), sy(c.nums[3]),
                        sx(c.nums[2] + c.nums[4]), sy(c.nums[3] + c.nums[5]), paint)
                    paint.color = Color.WHITE
                    paint.textSize = (12.0 * sScale()).toFloat()
                    canvas.drawText("extFrame blank (hwui fallback)",
                        sx(c.nums[2] + 8), sy(c.nums[3] + 20), paint)
                }
            }
        }
        paint.shader = null
    }
}

"##;

// Generated only for apps declaring a list (0.7.0): framework ListView
// recycling — only visible rows are bound, convertView is reused, and
// every bind is timed/counted for the Lab list test.
pub(crate) const LIST_ADAPTER: &str = r#"
class LaghuListAdapter(
    private val countFn: () -> Int,
    private val rowFn: (Int) -> String,
    private val onBind: (Long, Boolean) -> Unit,
    private val onRowAction: (Int, Int) -> Unit = { _, _ -> }
) : BaseAdapter() {
    override fun getCount(): Int = countFn()
    override fun getItem(position: Int): Any = rowFn(position)
    override fun getItemId(position: Int): Long = position.toLong()
    companion object {
        // Budget-capped cover cache (Phase 3.2): 16MB LRU, decode
        // downsampled to <=256px on the bind path from SAF URI;
        // failures return null -> labelled placeholder, never crash.
        private val coverCache = object : LruCache<String, Bitmap>(16 * 1024 * 1024) {
            override fun sizeOf(key: String, value: Bitmap): Int = value.byteCount
        }
        private val coverExecutor = java.util.concurrent.Executors.newFixedThreadPool(2)
        @Volatile var coverAsyncDecodes = 0
        @Volatile var coverCacheHits = 0
        @Volatile var coverDecodeFailures = 0
        @Volatile var coverPlaceholders = 0
        @Volatile var coverDetailLoads = 0
        fun coverStats(): String =
            "PASS cover asyncDecodes=" + coverAsyncDecodes + " cacheHits=" + coverCacheHits +
            " decodeFailures=" + coverDecodeFailures + " placeholders=" + coverPlaceholders +
            " detailLoads=" + coverDetailLoads + " cacheBytes=" + coverCache.size() +
            " cacheCapMb=16 downsamplePx=256 corruptCover=labelled-placeholder(never-crash)"
        fun trimCoverCache(): String {
            val bytes = coverCache.size(); coverCache.evictAll()
            return "coverCacheTrimmedBytes=" + bytes + " coverAsyncDecodes=" + coverAsyncDecodes +
                " coverCacheHits=" + coverCacheHits
        }
        // Async decode off the bind thread (0.20.0): placeholder first,
        // decode on a 2-thread pool, deliver on UI only if the view
        // still wants this URI (recycled-row guard via tag).
        fun loadCoverAsync(iv: ImageView, uriString: String) {
            iv.tag = uriString
            coverCache.get(uriString)?.let { coverCacheHits++; iv.setImageBitmap(it); return }
            iv.setImageBitmap(null)
            coverExecutor.execute {
                coverAsyncDecodes++
                val bmp = coverBitmap(iv.context, uriString)
                if (bmp == null) coverDecodeFailures++
                iv.post { if (iv.tag == uriString) {
                    if (bmp != null) iv.setImageBitmap(bmp)
                    else { coverPlaceholders++; iv.setImageBitmap(null)
                        iv.contentDescription = "Cover art placeholder — image missing or corrupt" }
                } }
            }
        }
        fun coverBitmap(context: Context, uriString: String): Bitmap? {
            coverCache.get(uriString)?.let { return it }
            return try {
                val uri = Uri.parse(uriString)
                val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                context.contentResolver.openInputStream(uri)?.use {
                    BitmapFactory.decodeStream(it, null, bounds)
                }
                var sample = 1
                while (bounds.outWidth / sample > 256 || bounds.outHeight / sample > 256) sample *= 2
                val opts = BitmapFactory.Options().apply { inSampleSize = sample }
                val bmp = context.contentResolver.openInputStream(uri)?.use {
                    BitmapFactory.decodeStream(it, null, opts)
                }
                if (bmp != null) coverCache.put(uriString, bmp)
                bmp
            } catch (e: Exception) { null }
        }
    }
    // Styled rows (0.31.0 material update): the row template may
    // carry a \u0002row:<spec>: part for the card itself; each
    // part may carry text/button2/switch2 specs. Specs are
    // semicolon k=v token values computed in Laghu per row; the
    // adapter only parses and applies material/spacing.
    private fun laghuColor(s: String?): Int? =
        if (s.isNullOrEmpty()) null else try { android.graphics.Color.parseColor(s) } catch (e: Exception) { null }
    private fun laghuSpec(spec: String): Map<String, String> =
        spec.split(";").mapNotNull { kv ->
            val i = kv.indexOf('='); if (i <= 0) null else kv.substring(0, i) to kv.substring(i + 1)
        }.toMap()
    private fun laghuNum(spec: Map<String, String>, key: String, default: Float): Float =
        spec[key]?.toFloatOrNull() ?: default
    private fun laghuApplyMaterial(view: View, spec: Map<String, String>, defaultRadius: Float) {
        val surface = laghuColor(spec["bg"]) ?: 0
        LaghuMaterial.apply(
            view, LaghuMaterialDrawable(), surface,
            laghuNum(spec, "r", defaultRadius),
            laghuNum(spec, "el", 0f),
            laghuColor(spec["sc"]) ?: 0,
            laghuNum(spec, "sa", 0.32f),
            laghuNum(spec, "sx", 0f),
            laghuNum(spec, "sy", 0f),
            laghuNum(spec, "ss", 0.5f),
            spec["sd"] ?: "down",
            laghuColor(spec["tc"]) ?: 0,
            laghuNum(spec, "tw", 0f),
            laghuColor(spec["bc"]) ?: 0,
            laghuNum(spec, "bw", 0f))
    }
    private fun laghuPadding(view: View, spec: Map<String, String>, dx: Float, dy: Float) {
        val start = laghuNum(spec, "ps", laghuNum(spec, "px", laghuNum(spec, "p", dx)))
        val top = laghuNum(spec, "pt", laghuNum(spec, "py", laghuNum(spec, "p", dy)))
        val end = laghuNum(spec, "pe", laghuNum(spec, "px", laghuNum(spec, "p", dx)))
        val bottom = laghuNum(spec, "pb", laghuNum(spec, "py", laghuNum(spec, "p", dy)))
        view.setPaddingRelative(
            LaghuMaterial.dp(view, start), LaghuMaterial.dp(view, top),
            LaghuMaterial.dp(view, end), LaghuMaterial.dp(view, bottom))
    }
    fun isHeaderRow(position: Int): Boolean {
        if (position < 0 || position >= countFn()) return false
        return rowFn(position).split("\u001F").any { part ->
            part.startsWith("\u0002text:") &&
                laghuSpec(part.removePrefix("\u0002text:").substringBefore(":"))["h"] == "1"
        }
    }
    fun stickyHeaderFor(position: Int): String {
        var i = minOf(position, countFn() - 1)
        while (i >= 0) {
            for (part in rowFn(i).split("\u001F")) {
                if (part.startsWith("\u0002text:")) {
                    val rest = part.removePrefix("\u0002text:")
                    if (laghuSpec(rest.substringBefore(":"))["h"] == "1") {
                        return rest.substringAfter(":", "")
                    }
                }
            }
            i--
        }
        return ""
    }
    // Multi-field rows: outer transparent layout reserves shadow
    // room, inner card carries row material and part gaps. A tag
    // part wraps its content and can never stretch over the
    // action row; consecutive actions share one gapped row.
    override fun getView(position: Int, convertView: View?, parent: ViewGroup): View {
        val t0 = System.nanoTime()
        val recycled = convertView is LinearLayout
        val rowLayout = (convertView as? LinearLayout) ?: LinearLayout(parent.context).apply {
            orientation = LinearLayout.VERTICAL
            minimumHeight = (48 * resources.displayMetrics.density).toInt()
        }
        rowLayout.orientation = LinearLayout.VERTICAL
        rowLayout.clipChildren = false
        rowLayout.clipToPadding = false
        rowLayout.removeAllViews()
        rowLayout.background = null
        rowLayout.elevation = 0f
        val allParts = rowFn(position).split("\u001F")
        val rowSpec = allParts.firstOrNull()
            ?.takeIf { it.startsWith("\u0002row:") }
            ?.let { laghuSpec(it.removePrefix("\u0002row:").substringBefore(":")) }
            ?: emptyMap()
        val hasRowSpec = allParts.firstOrNull()?.startsWith("\u0002row:") == true
        val parts = if (hasRowSpec) allParts.drop(1) else allParts
        val density = parent.resources.displayMetrics.density
        if (hasRowSpec) {
            val elevation = laghuNum(rowSpec, "el", 0f)
            val reserveX = maxOf(4f, elevation * 0.85f + kotlin.math.abs(laghuNum(rowSpec, "sx", 0f)))
            val reserveY = maxOf(3f, elevation * 0.65f + kotlin.math.abs(laghuNum(rowSpec, "sy", 0f)))
            rowLayout.setPadding(
                (reserveX * density).toInt(), (reserveY * density).toInt(),
                (reserveX * density).toInt(), (reserveY * density).toInt())
        } else {
            val pad = (8 * density).toInt()
            rowLayout.setPadding(pad * 2, pad, pad * 2, pad)
        }
        val cardLayout = LinearLayout(parent.context).apply {
            orientation = LinearLayout.VERTICAL
            clipChildren = false
            clipToPadding = false
        }
        if (hasRowSpec) {
            laghuPadding(cardLayout, rowSpec, 16f, 12f)
            laghuApplyMaterial(cardLayout, rowSpec, 0f)
        }
        val rowGap = laghuNum(rowSpec, "rg", laghuNum(rowSpec, "g", if (hasRowSpec) 8f else 0f))
        LaghuMaterial.gap(cardLayout, rowGap, true)
        rowLayout.addView(cardLayout, LinearLayout.LayoutParams(-1, -2))
        var actionRow: LinearLayout? = null
        fun ensureActionRow(): LinearLayout {
            val existing = actionRow
            if (existing != null) return existing
            val created = LinearLayout(parent.context).apply {
                orientation = LinearLayout.HORIZONTAL
                clipChildren = false
                clipToPadding = false
            }
            LaghuMaterial.gap(created,
                laghuNum(rowSpec, "ag", laghuNum(rowSpec, "cg", laghuNum(rowSpec, "g", 8f))), false)
            cardLayout.addView(created, LinearLayout.LayoutParams(-1, -2))
            actionRow = created
            return created
        }
        for (i in parts.indices) {
            val part = parts[i]
            if (part.startsWith("\u0002cover:")) {
                actionRow = null
                val uri = part.removePrefix("\u0002cover:")
                if (uri.isNotEmpty()) {
                    val iv = ImageView(parent.context)
                    iv.contentDescription = "Cover art"
                    val h = (120 * density).toInt()
                    cardLayout.addView(iv, LinearLayout.LayoutParams(-1, h))
                    loadCoverAsync(iv, uri)
                } else {
                    coverPlaceholders++
                    val tv = TextView(parent.context)
                    tv.text = "[cover: placeholder — no adjacent image]"
                    tv.textSize = 14f
                    tv.contentDescription = "Cover art placeholder"
                    cardLayout.addView(tv)
                }
            } else if (part.startsWith("\u0002switch:") || part.startsWith("\u0002button:")
                || part.startsWith("\u0002switch2:") || part.startsWith("\u0002button2:")) {
                val styled = part.startsWith("\u0002switch2:") || part.startsWith("\u0002button2:")
                val fields = part.substring(1).split(":", limit = 5)
                val rel = fields.getOrNull(1)?.toIntOrNull() ?: -1
                val isSwitch = fields[0].startsWith("switch")
                val spec = if (styled) laghuSpec(fields.getOrNull(if (isSwitch) 3 else 2) ?: "") else emptyMap()
                val label = fields.getOrNull(when {
                    styled && isSwitch -> 4
                    styled -> 3
                    isSwitch -> 3
                    else -> 2
                }) ?: ""
                if ((spec["e"] == "1" && label.isEmpty()) || spec["vis"] == "0") {
                    // Hidden/empty action: no view, no gap.
                } else if (isSwitch) {
                    val sw = android.widget.Switch(parent.context)
                    sw.text = label
                    sw.contentDescription = label
                    sw.isChecked = fields.getOrNull(2) == "1"
                    sw.minHeight = (48 * density).toInt()
                    laghuColor(spec["c"])?.let { sw.setTextColor(it) }
                    laghuApplyMaterial(sw, spec, 12f)
                    laghuPadding(sw, spec, 16f, 8f)
                    LaghuMaterial.switchColors(sw,
                        laghuColor(spec["th"]) ?: laghuColor(spec["bg"]) ?: 0xFFFFFFFF.toInt(),
                        laghuColor(spec["cth"]) ?: laghuColor(spec["selc"]) ?: 0xFFFFFFFF.toInt(),
                        laghuColor(spec["tr"]) ?: laghuColor(spec["bg"]) ?: 0xFF9E9E9E.toInt(),
                        laghuColor(spec["ctr"]) ?: laghuColor(spec["selbg"])
                            ?: laghuColor(spec["c"]) ?: laghuColor(spec["bg"]) ?: 0xFF22356E.toInt())
                    sw.setOnClickListener {
                        if (spec["hap"] == "1") sw.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP)
                        if (rel >= 0) onRowAction(rel, position)
                    }
                    val weight = laghuNum(spec, "wt", 1f)
                    ensureActionRow().addView(sw, LinearLayout.LayoutParams(0, -2, weight))
                } else {
                    val btn = Button(parent.context)
                    btn.text = label
                    btn.contentDescription = label
                    btn.minHeight = (48 * density).toInt()
                    btn.isAllCaps = false
                    laghuColor(spec["c"])?.let { btn.setTextColor(it) }
                    laghuApplyMaterial(btn, spec, 12f)
                    laghuPadding(btn, spec, 16f, 8f)
                    btn.setOnClickListener {
                        if (spec["hap"] == "1") btn.performHapticFeedback(android.view.HapticFeedbackConstants.KEYBOARD_TAP)
                        if (rel >= 0) onRowAction(rel, position)
                    }
                    val weight = laghuNum(spec, "wt", 1f)
                    ensureActionRow().addView(btn, LinearLayout.LayoutParams(0, -2, weight))
                }
            } else if (part.startsWith("\u0002text:")) {
                actionRow = null
                val rest = part.removePrefix("\u0002text:")
                val spec = laghuSpec(rest.substringBefore(":"))
                val content = rest.substringAfter(":", "")
                if (!((spec["e"] == "1" && content.isEmpty()) || spec["vis"] == "0")) {
                    val tv = TextView(parent.context)
                    tv.text = content
                    tv.textSize = spec["s"]?.toFloatOrNull() ?: if (i == 0) 16f else 14f
                    if (spec["b"] == "1" || spec["h"] == "1") {
                        tv.setTypeface(tv.typeface, android.graphics.Typeface.BOLD)
                    }
                    laghuColor(spec["c"])?.let { tv.setTextColor(it) }
                    val isTag = spec["tag"] == "1"
                    // A part painted in the card colour is not a
                    // slab over the card; the card already is
                    // that surface.
                    val sameAsCard = hasRowSpec && spec["bg"] != null && spec["bg"] == rowSpec["bg"]
                    if (!sameAsCard && (spec["bg"] != null || spec["el"] != null || spec["bc"] != null)) {
                        laghuApplyMaterial(tv, spec, if (isTag) 8f else 0f)
                    }
                    if (isTag) {
                        laghuPadding(tv, spec, 10f, 4f)
                        tv.gravity = android.view.Gravity.CENTER
                    } else if (spec["bg"] != null && !sameAsCard) {
                        laghuPadding(tv, spec, 8f, 4f)
                    } else if (spec.keys.any { it in setOf("p", "px", "py", "ps", "pe", "pt", "pb") }) {
                        laghuPadding(tv, spec, 0f, 0f)
                    }
                    tv.contentDescription = content
                    val gravity = when (spec["al"]) {
                        "center" -> android.view.Gravity.CENTER
                        "end" -> android.view.Gravity.END
                        "fill" -> android.view.Gravity.FILL
                        else -> android.view.Gravity.START
                    }
                    val width = if (isTag || spec["al"] in setOf("start", "center", "end")) -2 else -1
                    cardLayout.addView(tv, LinearLayout.LayoutParams(width, -2).apply {
                        this.gravity = gravity
                    })
                    // Legacy rows without a row spec: first styled
                    // background still paints the whole row card.
                    if (!hasRowSpec && i == 0 && spec["bg"] != null && !isTag) {
                        laghuApplyMaterial(rowLayout, spec, 0f)
                    }
                }
            } else {
                actionRow = null
                val tv = TextView(parent.context)
                tv.text = part
                tv.textSize = if (i == 0) 16f else 14f
                tv.contentDescription = part
                cardLayout.addView(tv)
            }
        }
        rowLayout.contentDescription = parts.map { part ->
            when {
                part.startsWith("\u0002text:") -> part.removePrefix("\u0002text:").substringAfter(":", "")
                part.startsWith("\u0002") -> ""
                else -> part
            }
        }.filter { it.isNotEmpty() }.joinToString(" ")
        onBind(System.nanoTime() - t0, recycled)
        return rowLayout
    }
}

"#;


/// Brain/library bridge (0.30.2): no Activity, no dummy screen.
/// Host app owns UI/lifecycle and calls typed setters/getters and
/// exposed funs; state serialize/restore is the persistence seam.
pub(crate) fn gen_brain_kotlin(gen: &Gen) -> String {
    let mut out = String::new();
    out.push_str("// Generated by laghu brain mode (0.30.2): library bridge, no Activity.\n");
    out.push_str(&format!("package {}\n\n", gen.package));
    out.push_str(&gen_enums(gen));
    out.push_str(&gen_typed_records(gen));
    out.push_str("class LaghuBrain {\n    companion object { init { System.loadLibrary(\"laghuapp\") } }\n");
    for f in &gen.fields {
        let cap = cap_first(&f.name);
        if gen.enums.iter().any(|(n,_)| *n==f.ty.name) {
            let _ = writeln!(out, "    external fun nativeGet{}(): String", cap);
            let _ = writeln!(out, "    external fun nativeSet{}(v: String): Boolean", cap);
            let _ = writeln!(out, "    fun set{}(v: String) {{ require(nativeSet{}(LaghuEnums.{}.require(v))) {{ \"unknown {} variant: \" + v }} }}", cap, cap, f.ty.name, f.ty.name);
            continue;
        }
        match cat_of_type(&f.ty) {
            Cat::ListStr|Cat::ListRec => { let _=writeln!(out,"    external fun nativeGet{}(): Array<String>",cap); let _=writeln!(out,"    external fun nativeGet{}Count(): Int",cap); let _=writeln!(out,"    external fun nativeGet{}Row(i: Int): String",cap); }
            Cat::ListInt => { let _=writeln!(out,"    external fun nativeGet{}(): LongArray",cap); let _=writeln!(out,"    external fun nativeGet{}Count(): Int",cap); let _=writeln!(out,"    external fun nativeGet{}Row(i: Int): String",cap); }
            Cat::Map => { let val=gen.field_map(&f.name).map(|(_,v)|v).unwrap_or_else(||"Int".into()); let _=writeln!(out,"    external fun nativeGet{}(key: String): {}",cap,if val=="String"{"String"}else{"Long"}); let _=writeln!(out,"    external fun nativeGet{}Count(): Int",cap); }
            Cat::Set => { let elem=gen.field_set(&f.name).unwrap_or_else(||"Int".into()); let _=writeln!(out,"    external fun nativeGet{}(v: {}): Boolean",cap,if elem=="String"{"String"}else{"Long"}); let _=writeln!(out,"    external fun nativeGet{}Count(): Int",cap); }
            Cat::Float => { let _=writeln!(out,"    external fun nativeGet{}(): Double",cap); let _=writeln!(out,"    external fun nativeSet{}(v: Double)",cap); }
            Cat::Unit => {}
            cat => { let _=writeln!(out,"    external fun nativeGet{}(): {}",cap,kotlin_type(cat)); let _=writeln!(out,"    external fun nativeSet{}(v: {})",cap,kotlin_type(cat)); }
        }
    }
    for (name,params,ret) in gen.exposed_funs() {
        let _ = writeln!(out, "    external fun native{}({}): {}", cap_first(name), gen.exposed_kotlin_params(params), kotlin_type(ret));
    }
    out.push_str("    external fun nativeSerialize(): String\n    external fun nativeRestore(v: String)\n    external fun nativeReset()\n    external fun nativePendingRequest(): String\n    external fun nativeClearPending()\n    external fun nativeJniCrossings(): Long\n    external fun nativeTrimMemory(): String\n    external fun nativeLabAllocStats(): String\n}\n");
    out
}
pub(crate) fn gen_kotlin(gen: &Gen) -> String {
    if gen.brain { return gen_brain_kotlin(gen); }
    let mut out = String::new();
    out.push_str("// Generated by laghu. Thin host: renders the UI tree, forwards events\n// to native logic, persists the state value, performs host-bridge work\n// (network/location) off the UI thread, and shows generated diagnostics.\n// No app logic lives here; every behaviour is generated from the .laghu source.\n");
    out.push_str(&format!("package {}\n\n", gen.package));
    if gen.background.is_some() || !gen.widgets.is_empty() {
        // Only apps declaring background/widget carry these imports/classes;
        // hello's generated host has no widget/background surface at all.
        out.push_str("import android.app.PendingIntent\nimport android.app.job.JobInfo\nimport android.app.job.JobParameters\nimport android.app.job.JobScheduler\nimport android.app.job.JobService\nimport android.appwidget.AppWidgetManager\nimport android.appwidget.AppWidgetProvider\nimport android.content.ComponentName\nimport android.os.PersistableBundle\nimport android.widget.RemoteViews\nimport java.text.SimpleDateFormat\nimport java.util.Date\n");
    }
    if gen.has_android_surface() {
        // Android correctness surface (0.9.0): SAF/share/deep-link host
        // code only when declared/used; hello/weather carry none of it.
        out.push_str("import android.content.ContentValues\nimport android.os.Environment\nimport android.provider.MediaStore\nimport android.provider.OpenableColumns\nimport java.security.MessageDigest\n");
        if gen.background.is_none() && gen.widgets.is_empty() {
            out.push_str("import java.text.SimpleDateFormat\nimport java.util.Date\n");
        }
    }
    if gen.has_facades() {
        // Declared facade host slot (Phase 1.5): vibrator surface for
        // the labVibrate demo implementation; apps with no facade
        // declaration carry none of it.
        out.push_str("import android.os.VibrationEffect\nimport android.os.Vibrator\n");
    }
    if gen.notification.is_some() {
        // Notification slice (0.8.0): only apps declaring `notification`
        // carry the channel/manager surface; hello/weather get none.
        if gen.background.is_none() && gen.widgets.is_empty() {
            out.push_str("import android.app.PendingIntent\n");
        }
        out.push_str("import android.app.Notification\nimport android.app.NotificationChannel\nimport android.app.NotificationManager\n");
    }
    out.push_str(r#"import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.Shader
import android.graphics.Typeface
import android.text.TextUtils
import android.location.Geocoder
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Bundle
import android.os.Debug
import android.os.PowerManager
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.TextWatcher
import android.text.InputType
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.util.Log
import android.view.Choreographer
import android.view.View
import android.view.ViewGroup
import android.view.accessibility.AccessibilityNodeInfo
import android.view.WindowInsets
import android.widget.BaseAdapter
import android.widget.Button
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.AbsListView
import android.widget.GridView
import android.widget.ImageView
import android.widget.ListView
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import android.widget.ScrollView
import android.widget.TextView
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.util.Locale
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import org.json.JSONObject

"#);
    if gen.has_canvas() || !gen.font_roles.is_empty() {
        out.push_str(&gen_fonts(gen));
    }
    if gen.has_canvas() || gen.facades.iter().any(|f| f.0 == "extStats") {
        out.push_str(EXT_FRAME_REGISTRY);
    }
    if gen.has_canvas() { out.push_str(CANVAS_VIEW); }
    if gen.has_pad() { out.push_str(PAD_VIEW); }
    if gen.has_material_ui() { out.push_str(MATERIAL_HOST); }
    if gen.has_list_ui() { out.push_str(LIST_ADAPTER); }
    out.push_str(&gen_enums(gen));
    out.push_str(&gen_typed_records(gen));
    if gen.has_events() { out.push_str(&gen_events_object(gen)); }
    out.push_str("open class MainActivity : Activity() {\n");
    for f in &gen.fields {
        let cap = cap_first(&f.name);
        if gen.enums.iter().any(|(n, _)| *n == f.ty.name) {
            let _ = writeln!(out, "    external fun nativeGet{}(): String", cap);
            let _ = writeln!(out, "    external fun nativeSet{}(v: String): Boolean", cap);
            continue;
        }
        match cat_of_type(&f.ty) {
            Cat::ListStr | Cat::ListRec => {
                let _ = writeln!(out, "    external fun nativeGet{}(): Array<String>", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Row(i: Int): String", cap);
            }
            Cat::ListInt => {
                let _ = writeln!(out, "    external fun nativeGet{}(): LongArray", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
                let _ = writeln!(out, "    external fun nativeGet{}Row(i: Int): String", cap);
            }
            Cat::Map => {
                let val = gen.field_map(&f.name).map(|(_, v)| v).unwrap_or_else(|| "Int".into());
                let _ = writeln!(out, "    external fun nativeGet{}(key: String): {}", cap,
                    if val == "String" { "String" } else { "Long" });
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::Set => {
                let elem = gen.field_set(&f.name).unwrap_or_else(|| "Int".into());
                let _ = writeln!(out, "    external fun nativeGet{}(v: {}): Boolean", cap,
                    if elem == "String" { "String" } else { "Long" });
                let _ = writeln!(out, "    external fun nativeGet{}Count(): Int", cap);
            }
            Cat::Float => {
                let _ = writeln!(out, "    external fun nativeGet{}(): Double", cap);
                let _ = writeln!(out, "    external fun nativeSet{}(v: Double)", cap);
            }
            cat => {
                let _ = writeln!(out, "    external fun nativeGet{}(): {}", cap, kotlin_type(cat));
                let _ = writeln!(out, "    external fun nativeSet{}(v: {})", cap, kotlin_type(cat));
            }
        }
    }
    for (name, params, ret) in gen.exposed_funs() {
        let _ = writeln!(out, "    external fun native{}({}): {}", cap_first(name), gen.exposed_kotlin_params(params), kotlin_type(ret));
    }
    for i in 0..gen.buttons().len() {
        let _ = writeln!(out, "    external fun nativeEvent{}()", i);
    }
    for i in 0..gen.row_actions().len() {
        let _ = writeln!(out, "    external fun nativeRowEvent{}(position: Int)", i);
    }
    if gen.tick.is_some() {
        out.push_str("    external fun nativeTick()\n");
    }
    out.push_str("    external fun nativeSerialize(): String\n");
    if gen.uses_time_intrinsics() {
        out.push_str("    external fun nativeInitTimeBridge()\n");
    }
    if gen.uses_intrinsic("pickLibraryFolder") {
        out.push_str("    external fun nativeImportLibrary(catalogue: String): String\n");
        out.push_str("    external fun nativeMarkLibraryPlayed(uri: String, epochDay: Long): String\n");
    }
    if gen.has_catalogue() {
        out.push_str("    external fun nativeImportCatalogue(catalogue: String): String\n");
    }
    if gen.has_saf_facade() {
        // SAF byte streaming (seam 0.3): native owns the detached
        // fds (closes them), hashes/copies through a bounded
        // 256KB buffer; progress/cancel cross via atomics.
        out.push_str("    external fun nativeSafHashFd(fd: Int): String\n");
        out.push_str("    external fun nativeSafCopyFd(srcFd: Int, dstFd: Int): String\n");
        out.push_str("    external fun nativeSafIoProgress(): Long\n");
        out.push_str("    external fun nativeSafIoCancel()\n");
    }
    if gen.dev_reload { out.push_str("    external fun nativeReloadProbe(): String\n"); }
    out.push_str("    external fun nativeRestore(v: String)\n");
    out.push_str("    external fun nativePendingRequest(): String\n");
    out.push_str("    external fun nativeClearPending()\n");
    out.push_str("    external fun nativeReset()\n");
    out.push_str("    external fun nativeJniCrossings(): Long\n");
    out.push_str("    external fun nativeTrimMemory(): String\n");
    out.push_str("    external fun nativeCurrentScreen(): Int\n");
    out.push_str("    external fun nativeBack(): Boolean\n");
    out.push_str("    external fun nativeNavDepth(): Int\n");
    out.push_str("    external fun nativeNavigate(idx: Int)\n");
    if gen.has_canvas() {
        out.push_str("    external fun nativeCanvasCommands(idx: Int): String\n");
    }
    if gen.lab_items_field().is_some() {
        out.push_str("    external fun nativeLabEnsureItems(): String\n");
        // Declared so reflective clear actually resolves (0.17.1 audit:
        // C defined it, host never declared it, release was always
        // labelled unavailable).
        out.push_str("    external fun nativeLabClearItems(): String\n");
    }
    if gen.uses_intrinsic("labEffectTable") {
        out.push_str("    external fun nativeLabEffectTable(): String\n");
    }
    if gen.uses_intrinsic("labLayout") {
        out.push_str("    external fun nativeLabLayout(): String\n");
    }
    // Phase 2.6: memoryScenario afterGc reads alloc accounting, so
    // the external must exist for any app running that host test
    // (matched app found this: unresolved reference at kotlinc).
    // Always declared (0.25.0): HOST_BODY memoryScenario code calls
    // it unconditionally; CRT bench (labResult, no memory surface)
    // exposed unresolved reference at kotlinc.
    out.push_str("    external fun nativeLabAllocStats(): String\n");
    if gen.uses_host_test("jniBatch") || gen.uses_intrinsic("labJniWork") {
        out.push_str("    external fun nativeLabJniWork(start: Long, count: Long): Long\n");
    }
    if gen.has_tasks() {
        out.push_str("    external fun nativeTaskPoll(): Int\n");
        out.push_str("    external fun nativeTaskActive(): Int\n");
        out.push_str("    external fun nativeTaskStats(): String\n");
        out.push_str("    external fun nativeTaskCancelAll()\n");
    }
    if gen.has_weather_facade() {
        out.push_str("    external fun nativeWeatherResult(label: String, latMicro: Long, lonMicro: Long, tempF: Long, condition: String, hourlyTab: String, status: String)\n");
        out.push_str("    external fun nativeWeatherError(msg: String)\n");
    }
    let _ = writeln!(out, "    private val schemaFingerprint = \"{}\"", schema_fingerprint(gen));
    let _ = writeln!(out, "    private val hasWeatherFacade = {}", gen.has_weather_facade());
    let _ = writeln!(out, "    private val devReload = {}", gen.dev_reload);
    let _ = writeln!(out, "    private val crtAutoAnimate = {}",
        gen.has_crt_canvas() && gen.fields.iter().any(|f| f.name == "animTick"));
    // Generated energy-contract constants (0.8.0): Lab verdicts check
    // these on device; -1 means the declaration is absent.
    let _ = writeln!(out, "    private val effectTable = \"{}\"", c_escape(&effect_table_text(gen.prog)));
    // Generated toolchain constants (0.12.0): Lab Toolchain verdicts
    // check these on device; gallery/context numbers are host-computed
    // at compile time and labelled as such in the verdicts.
    let _ = writeln!(out, "    private val toolchainInfo = \"{}\"", c_escape(&toolchain_info_text(gen.prog)));
    let _ = writeln!(out, "    private val galleryCodeCount = {}", ERROR_CODE_FIXES.len());
    let _ = writeln!(out, "    private val contextBytes = {}", context_dump(gen.prog, None).len());
    let _ = writeln!(out, "    private val sourceBytes = {}", gen.prog.source_bytes);
    // IME/a11y declared counts (0.24.0): from real .laghu
    // declarations, so the verdict is populated without a keyboard
    // session or a visit to the declaring screen.
    {
        let d = gen.ime_a11y_declared();
        for (name, v) in [("declaredImeInputTypes", d[0]), ("declaredAutofillHints", d[1]),
            ("declaredImeActions", d[2]), ("declaredLiveRegions", d[3]),
            ("declaredCustomActions", d[4]), ("declaredFocusOrderNodes", d[5])] {
            let _ = writeln!(out, "    private val {} = {}", name, v);
        }
    }
    let _ = writeln!(out, "    private val laghuFullscreen = {}", gen.fullscreen);
    let _ = writeln!(out, "    private val notificationDeclared = {}", gen.notification.is_some());
    let _ = writeln!(out, "    private val notificationChannelId = \"{}\"",
        c_escape(gen.notification.as_ref().map(|(_, c, _)| c.as_str()).unwrap_or("")));
    let _ = writeln!(out, "    private val bgIntervalMinutes = {}L",
        gen.background.as_ref().map(|(m, _)| *m).unwrap_or(-1));
    let _ = writeln!(out, "    private val budgetWakeupsPerDay = {}L",
        gen.budget.as_ref().and_then(|b| b.0).unwrap_or(-1));
    let _ = writeln!(out, "    private val budgetIntervalFloorMinutes = {}L",
        gen.budget.as_ref().and_then(|b| b.1).unwrap_or(-1));
    for (name, v) in [("budgetPssCapMb", gen.budget.as_ref().and_then(|b| b.2)),
        ("budgetHeapCapMb", gen.budget.as_ref().and_then(|b| b.3)),
        ("budgetHandlerAllocBytes", gen.budget.as_ref().and_then(|b| b.4)),
        ("budgetFrameAllocBytes", gen.budget.as_ref().and_then(|b| b.5)),
        ("budgetColdStartCapMs", gen.budget.as_ref().and_then(|b| b.6)),
        ("budgetApkCapKb", gen.budget.as_ref().and_then(|b| b.7)),
        ("budgetNativeCapKb", gen.budget.as_ref().and_then(|b| b.8)),
        ("budgetVendoredCapKb", gen.budget.as_ref().and_then(|b| b.9))] {
        let _ = writeln!(out, "    private val {} = {}L", name, v.unwrap_or(-1));
    }
    let _ = writeln!(out, "    private val wakeLockDeclared = {}", gen.wake_lock.is_some());
    let _ = writeln!(out, "    private val wakeLockTimeoutMinutes = {}L",
        gen.wake_lock.as_ref().and_then(|(_, t)| *t).unwrap_or(-1));
    // Generated Android-correctness constants (0.9.0): declarations the
    // host validates incoming intents against before native code runs.
    let _ = writeln!(out, "    private val shareTargetDeclared = {}", gen.share_target.is_some());
    let _ = writeln!(out, "    private val shareTargetMime = \"{}\"",
        c_escape(gen.share_target.as_ref().map(|(m, _)| m.as_str()).unwrap_or("")));
    let _ = writeln!(out, "    private val shareTargetField = \"{}\"",
        c_escape(gen.share_target.as_ref().map(|(_, f)| f.as_str()).unwrap_or("")));
    let _ = writeln!(out, "    private val shareTargetSetter = \"{}\"",
        gen.share_target.as_ref().map(|(_, f)| format!("nativeSet{}", cap_first(f))).unwrap_or_default());
    let _ = writeln!(out, "    private val deepLinkDeclared = {}", gen.deep_link.is_some());
    let _ = writeln!(out, "    private val deepLinkUri = \"{}\"",
        c_escape(gen.deep_link.as_ref().map(|(u, _)| u.as_str()).unwrap_or("")));
    let _ = writeln!(out, "    private val deepLinkScreenIndex = {}", gen.deep_link_screen_index());
    let _ = writeln!(out, "    private val safDeclared = {}",
        gen.uses_intrinsic("pickFile") || gen.uses_intrinsic("createFile")
        || gen.uses_intrinsic("saveToDownloads"));
    // UI tree bodies, generated per screen; host renders the screen on
    // top of the native navigation stack (0.5.0 multi-screen).
    let mut kgen = KGen { gen, counter: 0, event_idx: 0, canvas_idx: 0, row_action_idx: 0, parent_stack: Vec::new() };
    let mut body = String::new();
    body.push_str("        when (nativeCurrentScreen()) {\n");
    for (i, (_, _, sbody)) in gen.screens.iter().enumerate() {
        let _ = writeln!(body, "            {} -> {{", i);
        kgen.ui(sbody, "screenContainer", &mut body, "                ");
        body.push_str("            }\n");
    }
    body.push_str("            else -> { }\n        }\n");
    let mut host = HOST_BODY.replace("__UI_BODY__", &body);
    // LAGHU_DIAGNOSTICS=off hides the generated diag line/toggle/panel
    // surface for user-facing builds (code remains, surface removed).
    if std::env::var("LAGHU_DIAGNOSTICS").as_deref() == Ok("off") {
        host = host.replace("root.addView(diag)", "diag.visibility = android.view.View.GONE\n        root.addView(diag)");
        host = host.replace("root.addView(toggle)", "toggle.visibility = android.view.View.GONE\n        root.addView(toggle)");
        host = host.replace("root.addView(panel)", "panel.visibility = android.view.View.GONE\n        root.addView(panel)");
    }
    // Material preset selection colour (primary container) vs the
    // default indigo wash; resolved after the UI body is spliced in.
    host = host.replace("__SELECTOR__", if gen.theme.as_deref() == Some("material") { "0xFFEADDFF.toInt()" } else { "0x553F51B5" });
    // onBack (slice 1.0): declared Laghu Back policy consumes root
    // Back (never exits); undeclared apps keep exit-at-root.
    host = host.replace("__ON_BACK__", if gen.has_on_back() {
        "        nativeOnBack(); persist(); refresh(); return true\n"
    } else { "" });
    // onPause (1.2a): declared background hook runs capture ->
    // drain -> commit -> drain before onPause's final persist.
    host = host.replace("__ON_PAUSE_HOOK__", if gen.has_on_pause() {
        "        nativeOnPause(); drainPending(); nativeOnPause(); drainPending()\n"
    } else { "" });
    host = host.replace("__THEME_ROOT__", if gen.theme.as_deref() == Some("material") {
        "root.setBackgroundColor(0xFFFFFBFE.toInt())\n        "
    } else { "" });
    if !gen.has_weather_facade() {
        // No weather intrinsics in this app: drop the facade entirely and
        // leave honest stubs, so e.g. hello carries no network/location code.
        if let (Some(a), Some(b)) = (host.find("// WEATHER_FACADE_START"), host.find("// WEATHER_FACADE_END")) {
            let stubs = concat!(
                "    private fun handlePending(pending: String) { /* no host-bridge intrinsics in this app */ }\n",
                "    private fun onLocationPermissionResult(granted: Boolean) { /* no Location capability in this app */ }\n",
                "    private fun scenarioRefresh(): String = \"UI refresh (no weather facade in this app)\"\n",
                "    private fun scenarioOffline(): String = \"skipped: no weather facade in this app\"\n");
            host = format!("{}{}{}", &host[..a], stubs, &host[b + "// WEATHER_FACADE_END".len()..]);
        }
    }
    // Background/widget host surface: only generated when declared, so
    // apps without the declarations carry no job/widget code at all.
    let has_bg = gen.background.is_some();
    let has_widget = !gen.widgets.is_empty();
    let interval_ms = gen.background.as_ref().map(|(m, _)| m * 60_000).unwrap_or(0);
    host = host.replace("__SCHEDULE_BG__",
        if has_bg { "        LaghuBridge.scheduleBackground(this)\n" } else { "" });
    host = host.replace("__UPDATE_WIDGET__",
        if has_widget { "        LaghuBridge.updateWidget(this)\n" } else { "" });
    host = host.replace("__MARK_UPDATED__",
        if has_widget { "LaghuBridge.markWidgetUpdated(this@MainActivity); " } else { "" });
    host = host.replace("__BG_TEST_BUTTON__",
        if has_bg { "        diagButton(panel, \"Run background job now (test)\") { LaghuBridge.runBackgroundNow(this) }\n" } else { "" });
    host = host.replace("__BG_SCENARIO_STEP__",
        if has_bg { "            step(\"backgroundRefresh\", true, LaghuBridge.backgroundScenarioDetail(this))\n" } else { "" });
    host = host.replace("__BG_DIAG__",
        if has_bg { "background=${LaghuBridge.backgroundDiag(this)}" }
        else { "wakeups=0 backgroundJobs=0 (none declared) notificationsPosted=$notificationsPosted fetchesCoalesced=$fetchesCoalesced pingNetworkCalls=$pingNetworkCalls wakeLocksAcquired=$wakeLocksAcquired" });
    // Effects & energy surfaces (0.8.0): generated only when declared/
    // used, so hello carries no notification/ping/wake-lock code at all.
    let notify_host = if gen.notification.is_some() {
        NOTIFY_HOST.replace("__NOTIFY_DISPLAY_NAME__",
            &c_escape(gen.notification.as_ref().map(|(_, _, d)| d.as_str()).unwrap_or("Alerts")))
    } else { NOTIFY_STUB.to_string() };
    host = host.replace("__NOTIFY_HOST__", &notify_host);
    host = host.replace("__PING_HOST__",
        if gen.uses_intrinsic("pingNetwork") { PING_HOST } else { PING_STUB });
    host = host.replace("__WAKELOCK_HOST__",
        if gen.wake_lock.is_some() { WAKELOCK_HOST } else { WAKELOCK_STUB });
    host = host.replace("__ANDROID_HOST__",
        if gen.has_android_surface() { ANDROID_HOST } else { ANDROID_STUB });
    host = host.replace("__LIBRARY_HOST__",
        if gen.uses_intrinsic("pickLibraryFolder") || gen.uses_intrinsic("launchAtomic") { LIBRARY_HOST } else { LIBRARY_STUB });
    host = host.replace("__SAF_HOST__",
        if gen.has_saf_facade() { SAF_HOST } else { SAF_STUB });
    // SAF event migration (0.30.2): declared event safStatus pushes
    // every status line into state (persist+refresh once); no poll.
    host = host.replace("__SAF_PUSH__",
        if gen.events.iter().any(|(n, ty, _)| n == "safStatus" && ty.name == "String") {
            "LaghuEvents.emitSafStatus(line);"
        } else { "/* poll-only: declare event safStatus: String into <field> for push (0.30.2) */" });
    // SAF catalogue import (bundle 1.1): only apps declaring the
    // catalogue shape get the import call in scan; the bench and
    // every other safCmd app keep the exact 0.3 scan.
    host = host.replace("// __SAF_CATALOGUE_IMPORT__",
        if gen.has_catalogue() { SAF_CATALOGUE_IMPORT } else { "" });
    host = host.replace("__TASK_HOST__",
        if gen.has_tasks() { TASK_HOST } else { TASK_STUB });
    // Declared facades (Phase 1.5): dispatch branch + generated host
    // surface only when a facade is declared; hello/weather carry no
    // facade code, slot, or permission at all.
    host = host.replace("__FACADE_DISPATCH__",
        if gen.has_facades() {
            "                    else -> if (parts[0].startsWith(\"facade:\")) handleFacadeRequest(parts) else handlePending(line)"
        } else { "                    else -> handlePending(line)" });
    host = host.replace("__FACADE_HOST__",
        &if gen.has_facades() { gen_facade_host(gen) } else { String::new() });
    // Energy drain scenarios (0.13.0 Phase 0.3): generated only when
    // a drain host test is used; weather/hello get empty placeholders
    // and carry no drain code, strings, or verdict fields.
    let has_drain = ["drainIdle", "drainAnim", "drainFetch"]
        .iter().any(|n| gen.uses_host_test(n));
    host = host.replace("__DRAIN_HOST__", if has_drain { DRAIN_HOST } else { "" });
    host = host.replace("__DRAIN_DELIVER__", if has_drain {
        "                \"drainIdle\" -> \"nativeSetRDrainIdle\"\n                \"drainAnim\" -> \"nativeSetRDrainAnim\"\n                \"drainFetch\" -> \"nativeSetRDrainFetch\"\n"
    } else { "" });
    host = host.replace("__DRAIN_DISPATCH__", if has_drain {
        "            \"drainIdle\" -> { runDrainTest(\"drainIdle\"); return }\n            \"drainAnim\" -> { runDrainTest(\"drainAnim\"); return }\n            \"drainFetch\" -> { runDrainTest(\"drainFetch\"); return }\n            \"drainCancel\" -> { cancelDrainScenario(); return }\n"
    } else { "" });
    host = host.replace("__SECURITY_VERDICT__", &security_report(gen.prog).replace('"', "'"));
    host = host.replace("__COVER_DISPATCH__",
        if gen.has_list_ui() { "            \"cover\" -> { deliverLabResult(\"cover\", LaghuListAdapter.coverStats()); return }" }
        else { "            \"cover\" -> { deliverLabResult(\"cover\", \"PARTIAL cover noListSurface=true (no cover pipeline in this app)\"); return }" });
    host = host.replace("__ENERGY_DRAIN_NOTE__", if has_drain {
        "10min drain scenarios in Effects section, excluded from run-all"
    } else { "point read only" });
    host = host.replace("__DRAIN_RUNALL_NOTE__", if has_drain {
        "; drain600s excluded from run-all (long, Effects, unplugged)"
    } else { "" });
    host = host.replace("__LOAD_LIB__", if gen.dev_reload { RELOAD_LOAD_LIB } else {
        "companion object { @Volatile var reloadLoadError = \"\"; @Volatile var reloadBundleLoaded = false; fun ensureNativeLoaded(context: Context) { System.loadLibrary(\"laghuapp\") } }"
    });
    host = host.replace("__RELOAD_ONCREATE__", if gen.dev_reload { RELOAD_ONCREATE } else { "" });
    // Foreground tick (0.29.0): Handler loop while resumed only.
    // Honest energy: periodic work only while the screen is on and
    // the app is foreground; stops on pause, never wakes the device,
    // and is not a background wakeup in the budget arithmetic.
    if let Some((millis, when_field, _)) = &gen.tick {
        let ms = *millis;
        let delay_expr = match when_field {
            Some(field) => format!("if (nativeGet{}()) {}L else {}L", cap_first(field), ms, ms.max(1000)),
            None => format!("{}L", ms),
        };
        host = host.replace("__TICK_START__",
            "        startLaghuTick()\n");
        host = host.replace("__TICK_STOP__",
            "        stopLaghuTick()\n");
        let tick_host = format!(concat!(
            "    private val laghuTickHandler = android.os.Handler(android.os.Looper.getMainLooper())\n",
            "    private val laghuTickRunnable = object : Runnable {{\n",
            "        override fun run() {{ nativeTick(); afterTick(); laghuTickHandler.postDelayed(this, {}) }}\n",
            "    }}\n",
            "    private fun startLaghuTick() {{ laghuTickHandler.removeCallbacks(laghuTickRunnable); laghuTickHandler.postDelayed(laghuTickRunnable, {}) }}\n",
            "    private fun stopLaghuTick() {{ laghuTickHandler.removeCallbacks(laghuTickRunnable) }}\n"), delay_expr, delay_expr);
        host = host.replace("__TICK_HOST__", &tick_host);
    } else {
        host = host.replace("__TICK_START__", "");
        host = host.replace("__TICK_STOP__", "");
        host = host.replace("__TICK_HOST__", "");
    }
    // Appearance event (0.31.0): `event appearance: Bool into
    // <field>` receives the system night mode on every process
    // start (dark-mode toggles recreate the activity, so onCreate
    // is the delivery point; no poll, no listener held).
    host = host.replace("__APPEARANCE_ONCREATE__",
        if gen.events.iter().any(|(n, ty, _)| n == "appearance" && ty.name == "Bool") {
            "        emitAppearance((resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK) == android.content.res.Configuration.UI_MODE_NIGHT_YES)\n"
        } else { "" });
    host = host.replace("__ON_LAUNCH__", if gen.has_on_launch() {
        "        nativeOnLaunch(); persist()\n"
    } else { "" });
    host = host.replace("__EVENT_REGISTER__",
        if gen.has_events() { "        LaghuEvents.attach(this)\n" } else { "" });
    host = host.replace("__EVENT_DETACH__",
        if gen.has_events() { "LaghuEvents.detach(this); " } else { "" });
    host = host.replace("__EVENT_HOST__",
        &if gen.has_events() { gen_event_methods(gen) } else { String::new() });
    host = host.replace("__TIME_INIT__",
        if gen.uses_time_intrinsics() { "        nativeInitTimeBridge()\n" } else { "" });
    host = host.replace("__RELOAD_HOST__", if gen.dev_reload { RELOAD_HOST } else { RELOAD_STUB });
    host = host.replace("__RELOAD_RESULT__", if gen.dev_reload {
        "        if (requestCode == 61) { handleReloadPick(resultCode, data); return }\n"
    } else { "" });
    host = host.replace("__HISTORY_HOST__", if gen.fields.iter().any(|f| f.name == "labResult") { HISTORY_HOST } else { HISTORY_STUB });
    host = host.replace("__ALLOC_DIAG__",
        if gen.uses_intrinsic("labAllocStats") { " alloc=${nativeLabAllocStats()}" } else { "" });
    out.push_str(&host);
    out.push_str(STATE_STORE);
    if gen.dev_reload {
        out.push_str("\nclass ReloadActivity : MainActivity()\n");
    }
    if gen.has_weather_facade() || has_bg || has_widget {
        out.push_str(&gen_bridge(gen, interval_ms));
    }
    if gen.uses_time_intrinsics() {
        out.push_str(TIME_BRIDGE);
    }
    if gen.package != "app.laghu.proto" {
        out = out.replace("app.laghu.proto", &gen.package);
    }
    out
}

// java.time bridge for the wall-clock intrinsics (0.29.0), generated
// only for apps using them. DST policy: gap advances to the first
// valid minute (the transition instant); overlap uses the earlier
// offset, i.e. the first occurrence.
pub(crate) const TIME_BRIDGE: &str = r#"
object LaghuTime {
    @JvmStatic fun localEpochMs(day: Long, hour: Long, minute: Long): Long {
        val zone = java.time.ZoneId.systemDefault()
        val ldt = java.time.LocalDate.ofEpochDay(day).atTime(hour.toInt(), minute.toInt())
        val transition = zone.rules.getTransition(ldt)
        if (transition != null && transition.isGap) return transition.instant.toEpochMilli()
        val offsets = zone.rules.getValidOffsets(ldt)
        return ldt.toInstant(offsets[0]).toEpochMilli()
    }
    @JvmStatic fun epochLocalDay(epochMs: Long): Long =
        java.time.Instant.ofEpochMilli(epochMs).atZone(java.time.ZoneId.systemDefault()).toLocalDate().toEpochDay()
    @JvmStatic fun epochLocalMinute(epochMs: Long): Long {
        val zdt = java.time.Instant.ofEpochMilli(epochMs).atZone(java.time.ZoneId.systemDefault())
        return (zdt.hour * 60 + zdt.minute).toLong()
    }
}
"#;

// Generated facade host surface (Phase 1.5), emitted only when the
// .laghu source declares a facade: the dispatch table drained from
// the pending queue (`facade:<name>` + escaped plain arguments) and
// the `LaghuFacade` implementation slot — one function per declared
// facade. Known demo names with their exact declared shape get a
// real implementation from the generated host template library
// (labDeviceInfo via Build, labVibrate via Vibrator); any other
// declared facade gets a labelled stub returning the type default
// (PARTIAL stub-not-implemented for String results), never a fake
// pass. That is the extension point: declaration + bridge + slot in
// source, real implementations for new platform surfaces land in
// this generated host template library — not in the checker, and
// not as arbitrary Kotlin written in .laghu (ceiling). Results are
// delivered into the declared `into` state field via its generated
// native setter, then persist+refresh; there is no synchronous
// return value (the Laghu call returned a placeholder).
// GeckoView browser facade (0.24.0 spike): Laghu chrome/state around

/// Custom host manifest fragments (0.29.0): an app may ship
/// android/manifest-permissions.xml (uses-permission elements,
/// spliced before <application>) and android/manifest-components.xml
/// (activity/service/receiver/provider elements, spliced before
/// </application>) beside its .laghu source. The compiler splices
/// them verbatim; aapt2 validates the result at packaging time.
pub(crate) fn apply_manifest_fragments(manifest: &str, permissions: &str, components: &str) -> String {
    let mut out = manifest.to_string();
    if !permissions.trim().is_empty() {
        out = out.replacen("    <application", &format!("{}\n    <application", permissions.trim_end()), 1);
    }
    if !components.trim().is_empty() {
        out = out.replacen("    </application>", &format!("{}\n    </application>", components.trim_end()), 1);
    }
    out
}

pub(crate) fn gen_manifest(gen: &Gen) -> String {
    let mut perms: BTreeSet<&str> = BTreeSet::new();
    for p in gen.screens.iter().flat_map(|(_, ps, _)| ps.iter()) {
        if p.kind == ParamKind::Cap && p.ty.name == "Location" {
            perms.insert("android.permission.ACCESS_COARSE_LOCATION");
            perms.insert("android.permission.ACCESS_FINE_LOCATION");
        }
    }
    // INTERNET only for actual network intrinsics: share sheet / SAF
    // are io too (0.9.0) but must not drag a network permission in.
    if gen.uses_intrinsic("fetchWeather") || gen.uses_intrinsic("searchCity")
        || gen.uses_intrinsic("pingNetwork") || gen.uses_intrinsic("httpGet")
        || gen.uses_intrinsic("httpPost") || gen.uses_host_test("drainFetch") {
        perms.insert("android.permission.INTERNET");
    }
    for eff in gen.prog.effects.values() {
        if eff.contains("gps") {
            perms.insert("android.permission.ACCESS_COARSE_LOCATION");
            perms.insert("android.permission.ACCESS_FINE_LOCATION");
        }
    }
    if gen.notification.is_some() {
        // Runtime permission requested at use on API 33+ (0.8.0); the
        // manifest entry is generated from the notification declaration.
        perms.insert("android.permission.POST_NOTIFICATIONS");
    }
    if gen.wake_lock.is_some() {
        perms.insert("android.permission.WAKE_LOCK");
    }
    if gen.background.is_some() {
        // Persisted JobScheduler jobs survive reboot; Android requires
        // RECEIVE_BOOT_COMPLETED for setPersisted(true). The connectivity
        // constraint (NETWORK_TYPE_ANY) requires ACCESS_NETWORK_STATE —
        // missing it crashed 0.4.0 on launch with a SecurityException
        // from scheduleBackground in onCreate (device bug report
        // 2026-12-17). Both are normal permissions: no runtime prompt.
        perms.insert("android.permission.RECEIVE_BOOT_COMPLETED");
        if gen.has_weather_facade() {
            perms.insert("android.permission.ACCESS_NETWORK_STATE");
        }
    }
    if gen.facades.iter().any(|f| f.0.starts_with("browser")) {
        // GeckoView facade host (0.24.0): engine permissions from
        // Mozilla AAR manifest, generated only for browser apps.
        perms.insert("android.permission.INTERNET");
        perms.insert("android.permission.ACCESS_NETWORK_STATE");
        perms.insert("android.permission.WAKE_LOCK");
        perms.insert("android.permission.MODIFY_AUDIO_SETTINGS");
    }
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n");
    out.push_str("<!-- Generated by laghu from capabilities/effects in the .laghu source. -->\n");
    out.push_str("<manifest xmlns:android=\"http://schemas.android.com/apk/res/android\"\n");
    let _ = writeln!(out, "    package=\"{}\"", gen.package);
    let _ = writeln!(out, "    android:versionCode=\"{}\"", gen.version_code);
    let _ = writeln!(out, "    android:versionName=\"{}\">", gen.version_name);
    out.push_str("    <uses-sdk android:minSdkVersion=\"29\" android:targetSdkVersion=\"36\" />\n");
    // Form factors (Phase 3.4): TV/car installable, touchscreen
    // optional (D-pad/gamepad focus navigation in host).
    out.push_str("    <uses-feature android:name=\"android.software.leanback\" android:required=\"false\" />\n");
    out.push_str("    <uses-feature android:name=\"android.hardware.type.automotive\" android:required=\"false\" />\n");
    out.push_str("    <uses-feature android:name=\"android.hardware.touchscreen\" android:required=\"false\" />\n");
    for p in &perms {
        let _ = writeln!(out, "    <uses-permission android:name=\"{}\" />", p);
    }
    // Declared facade permissions (Phase 1.5): generated into the
    // manifest only when a facade declares them (deduplicated against
    // the capability/effect permissions above).
    {
        let mut facade_perms: BTreeSet<&str> = BTreeSet::new();
        for (_name, _params, _ret, _into, _effects, permission, _requires) in &gen.facades {
            if let Some(perm) = permission {
                if !perms.contains(perm.as_str()) && facade_perms.insert(perm.as_str()) {
                    let _ = writeln!(out, "    <uses-permission android:name=\"{}\" />", perm);
                }
            }
        }
    }
    let label = gen.app_label.clone().unwrap_or_else(|| format!("{} (Laghu)", gen.screen_name));
    // XML-escape the label (0.31.0): "Cupboard & Cart" must not
    // break the manifest.
    let label = label.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let cleartext = if gen.prog.decls.iter().any(|d| matches!(d, Decl::AllowCleartext { .. })) { "true" } else { "false" };
    let _ = writeln!(out, "    <application android:label=\"{}\" android:usesCleartextTraffic=\"{}\" android:theme=\"@android:style/Theme.Material.Light.NoActionBar\">", label, cleartext);
    // singleTop when share/deep-link intents can arrive while running,
    // so onNewIntent delivers them instead of stacking activities.
    let launch_mode = if gen.share_target.is_some() || gen.deep_link.is_some() {
        " android:launchMode=\"singleTop\""
    } else { "" };
    let orientation = gen.prog.decls.iter().find_map(|d| match d {
        Decl::Orientation { value, .. } => Some(format!(" android:screenOrientation=\"{}\"", value)),
        _ => None,
    }).unwrap_or_default();
    if !gen.brain {
    let _ = writeln!(out, "        <activity android:name=\".MainActivity\" android:exported=\"true\"{}{}>", launch_mode, orientation);
    out.push_str("            <intent-filter>\n");
    out.push_str("                <action android:name=\"android.intent.action.MAIN\" />\n");
    out.push_str("                <category android:name=\"android.intent.category.LAUNCHER\" />\n");
    out.push_str("                <category android:name=\"android.intent.category.LEANBACK_LAUNCHER\" />\n");
    out.push_str("            </intent-filter>\n");
    if let Some((mime, _field)) = &gen.share_target {
        out.push_str("            <intent-filter>\n");
        out.push_str("                <action android:name=\"android.intent.action.SEND\" />\n");
        out.push_str("                <category android:name=\"android.intent.category.DEFAULT\" />\n");
        let _ = writeln!(out, "                <data android:mimeType=\"{}\" />", mime);
        out.push_str("            </intent-filter>\n");
    }
    if let Some((uri, _screen)) = &gen.deep_link {
        if let Some((scheme, host, path)) = parse_deep_link(uri) {
            out.push_str("            <intent-filter>\n");
            out.push_str("                <action android:name=\"android.intent.action.VIEW\" />\n");
            out.push_str("                <category android:name=\"android.intent.category.DEFAULT\" />\n");
            out.push_str("                <category android:name=\"android.intent.category.BROWSABLE\" />\n");
            if path.is_empty() {
                let _ = writeln!(out, "                <data android:scheme=\"{}\" android:host=\"{}\" />", scheme, host);
            } else {
                let _ = writeln!(out, "                <data android:scheme=\"{}\" android:host=\"{}\" android:pathPrefix=\"{}\" />", scheme, host, path);
            }
            out.push_str("            </intent-filter>\n");
        }
    }
    out.push_str("        </activity>\n");
    }
    if gen.dev_reload {
        // Phase 2.1: dev-only second process; fresh JNI binding lets it
        // load a picked native bundle while state migrates across.
        out.push_str("        <activity android:name=\".ReloadActivity\" android:exported=\"false\" android:process=\":reload\" android:launchMode=\"singleTop\" android:taskAffinity=\"__PKG__.reload\" android:label=\"Laghu reload\" />\n");
    }
    for (wi, (_wname, wlabel, _)) in gen.widgets.iter().enumerate() {
        let suffix = if wi == 0 { String::new() } else { format!("{}", wi + 1) };
        let _ = writeln!(out, "        <receiver android:name=\".LaghuWidgetProvider{}\" android:exported=\"true\" android:label=\"{}\">",
            suffix, c_escape(wlabel));
        out.push_str("            <intent-filter>\n                <action android:name=\"android.appwidget.action.APPWIDGET_UPDATE\" />\n            </intent-filter>\n");
        let _ = writeln!(out, "            <meta-data android:name=\"android.appwidget.provider\" android:resource=\"@xml/laghu_widget{}_info\" />", suffix);
        out.push_str("        </receiver>\n");
    }
    if gen.background.is_some() {
        out.push_str("        <service android:name=\".LaghuRefreshJob\" android:exported=\"true\" android:permission=\"android.permission.BIND_JOB_SERVICE\" />\n");
    }
    out.push_str("    </application>\n</manifest>\n");
    out.replace("__PKG__", &gen.package)
}

#[cfg(test)]
pub(crate) fn generate(prog: &Program) -> Result<(String, String, String), Diag> {
    generate_dev(prog, false)
}
pub(crate) fn generate_dev(prog: &Program, dev_reload: bool) -> Result<(String, String, String), Diag> {
    let gen = Gen::new_dev(prog, dev_reload)?;
    Ok((gen_c(&gen), gen_kotlin(&gen), gen_manifest(&gen)))
}

// Generated Android resources (widget layout + appwidget metadata), only
// when a widget is declared. Paths are relative to the output directory.
pub(crate) fn gen_resources(prog: &Program) -> Vec<(String, String)> {
    let gen = match Gen::new(prog) { Ok(g) => g, Err(_) => return vec![] };
    if gen.widgets.is_empty() { return vec![]; }
    // One layout/info pair per declared widget (0.29.0): first widget
    // keeps laghu_widget names, later widgets laghu_widget2, ...
    let mut out: Vec<(String, String)> = Vec::new();
    let mut strings = String::from("<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n");
    for (wi, (_wname, wlabel, nodes)) in gen.widgets.iter().enumerate() {
        let suffix = if wi == 0 { String::new() } else { format!("{}", wi + 1) };
        let mut layout = String::from(concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
            "<!-- Generated by laghu: widget lines rendered from the state value. -->\n",
            "<LinearLayout xmlns:android=\"http://schemas.android.com/apk/res/android\"\n",
            "    android:id=\"@+id/widget_root\"\n",
            "    android:layout_width=\"match_parent\"\n",
            "    android:layout_height=\"match_parent\"\n",
            "    android:orientation=\"vertical\"\n",
            "    android:gravity=\"center_vertical\"\n",
            "    android:padding=\"16dp\"\n",
            "    android:background=\"@drawable/laghu_widget_bg\">\n"));
        for i in 0..nodes.len() {
            let (size, color, style) = match i {
                0 => ("16sp", "#10243E", " android:textStyle=\"bold\""),
                1 => ("34sp", "#10243E", " android:textStyle=\"bold\""),
                2 => ("16sp", "#243A52", ""),
                _ => ("13sp", "#44566B", ""),
            };
            layout.push_str(&format!(
                "    <TextView android:id=\"@+id/widget_line_{}\"\n        android:layout_width=\"match_parent\"\n        android:layout_height=\"wrap_content\"\n        android:maxLines=\"2\" android:ellipsize=\"end\"\n        android:textSize=\"{}\" android:textColor=\"{}\"{}\n        android:includeFontPadding=\"false\" />\n",
                i, size, color, style));
        }
        layout.push_str(concat!(
            "    <TextView android:id=\"@+id/widget_updated\"\n",
            "        android:layout_width=\"match_parent\"\n",
            "        android:layout_height=\"wrap_content\"\n",
            "        android:layout_marginTop=\"6dp\"\n",
            "        android:textSize=\"12sp\" android:textColor=\"#5A6B7D\" />\n",
            "</LinearLayout>\n"));
        let info = format!(concat!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
            "<!-- Generated by laghu. updatePeriodMillis=0: the app updates the\n",
            "     widget when state changes; no periodic widget wakeups (pillar 2). -->\n",
            "<appwidget-provider xmlns:android=\"http://schemas.android.com/apk/res/android\"\n",
            "    android:minWidth=\"160dp\"\n",
            "    android:minHeight=\"110dp\"\n",
            "    android:targetCellWidth=\"3\"\n",
            "    android:targetCellHeight=\"2\"\n",
            "    android:updatePeriodMillis=\"0\"\n",
            "    android:initialLayout=\"@layout/laghu_widget{}\"\n",
            "    android:resizeMode=\"horizontal|vertical\"\n",
            "    android:widgetCategory=\"home_screen\"\n",
            "    android:description=\"@string/laghu_widget{}_desc\" />\n"), suffix, suffix);
        strings.push_str(&format!("    <string name=\"laghu_widget{}_desc\">{}</string>\n",
            suffix, wlabel.replace('&', "&amp;").replace('<', "&lt;")));
        out.push((format!("res/layout/laghu_widget{}.xml", suffix), layout));
        out.push((format!("res/xml/laghu_widget{}_info.xml", suffix), info));
    }
    strings.push_str("</resources>\n");
    let background = concat!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n",
        "<!-- Generated by laghu: rounded widget card, theme-neutral. -->\n",
        "<shape xmlns:android=\"http://schemas.android.com/apk/res/android\"\n",
        "    android:shape=\"rectangle\">\n",
        "    <corners android:radius=\"16dp\" />\n",
        "    <solid android:color=\"#F2F5F8\" />\n",
        "    <stroke android:width=\"1dp\" android:color=\"#2E10243E\" />\n",
        "</shape>\n");
    out.push(("res/drawable/laghu_widget_bg.xml".into(), background.into()));
    out.push(("res/values/strings.xml".into(), strings));
    out
}

// Font roles + measured-text layout (0.30.0 F2/F3), generated when
// the app declares a canvas or a font role. LaghuFonts.apply sets
// family/weight/italic typeface, variable-font axes via
// fontVariationSettings (API 26+; wght from weight, opsz from the
// opsz field when not in axes), and OpenType features via
// fontFeatureSettings (tabular adds 'tnum'). Ceiling, labelled:
// axes/features only take effect when the resolved font carries
// them — a non-variable system font ignores variation settings,
// and weight falls back to bold/fake-bold below API 28.
pub(crate) fn gen_fonts(gen: &Gen) -> String {
    let mut out = String::new();
    out.push_str("// Font roles (0.30.0): per-role family/weight/axes/features/\n// tabular/opsz from `font <role> { ... }` declarations.\n");
    out.push_str("object LaghuFonts {\n");
    out.push_str("    data class Role(val family: String?, val weight: Int, val axes: String, val features: String, val italic: Boolean)\n");
    out.push_str("    private val roles = mapOf<String, Role>(\n");
    for (name, family, weight, axes, features, tabular, opsz, italic) in &gen.font_roles {
        let mut axis_parts: Vec<String> = axes.iter()
            .map(|(tag, v)| format!("'{}' {}", tag, v)).collect();
        if let Some(w) = weight {
            if !axes.iter().any(|(t, _)| t == "wght") {
                axis_parts.push(format!("'wght' {}", w));
            }
        }
        if let Some(o) = opsz {
            if !axes.iter().any(|(t, _)| t == "opsz") {
                axis_parts.push(format!("'opsz' {}", o));
            }
        }
        let mut feats: Vec<String> = features.iter().map(|f| format!("'{}'", f)).collect();
        if *tabular && !features.iter().any(|f| f == "tnum") {
            feats.push("'tnum'".into());
        }
        let _ = writeln!(out, "        \"{}\" to Role({}, {}, \"{}\", \"{}\", {}),",
            c_escape(name),
            family.as_ref().map(|f| format!("\"{}\"", c_escape(f))).unwrap_or_else(|| "null".into()),
            weight.unwrap_or(400),
            c_escape(&axis_parts.join(", ")),
            c_escape(&feats.join(", ")),
            italic);
    }
    out.push_str("    )\n");
    out.push_str(r#"    fun apply(paint: Paint, role: String) {
        val r = roles[role]
        if (r == null) {
            paint.typeface = Typeface.DEFAULT
            paint.isFakeBoldText = false
            if (Build.VERSION.SDK_INT >= 26) paint.fontVariationSettings = null
            paint.fontFeatureSettings = null
            return
        }
        paint.typeface = if (Build.VERSION.SDK_INT >= 28) {
            Typeface.create(Typeface.create(r.family ?: "sans-serif", Typeface.NORMAL), r.weight, r.italic)
        } else {
            val style = when {
                r.weight >= 600 && r.italic -> Typeface.BOLD_ITALIC
                r.weight >= 600 -> Typeface.BOLD
                r.italic -> Typeface.ITALIC
                else -> Typeface.NORMAL
            }
            if (r.family != null) Typeface.create(r.family, style)
            else Typeface.create(Typeface.DEFAULT, style)
        }
        paint.isFakeBoldText = Build.VERSION.SDK_INT < 28 && r.weight >= 600
        if (Build.VERSION.SDK_INT >= 26) {
            paint.fontVariationSettings = if (r.axes.isEmpty()) null else r.axes
        }
        paint.fontFeatureSettings = if (r.features.isEmpty()) null else r.features
    }
    fun apply(view: TextView, role: String) {
        apply(view.paint, role)
        view.typeface = view.paint.typeface
        if (Build.VERSION.SDK_INT >= 26) {
            view.fontVariationSettings = view.paint.fontVariationSettings
        }
        view.fontFeatureSettings = view.paint.fontFeatureSettings
        view.invalidate()
    }
}

// Measured text layout (0.30.0 F2): ellipsize/wrap/maxLines against
// a measured max width with the role's Paint. Shaping stays
// platform Paint (labelled ceiling); breakText/ellipsize are the
// platform's measured primitives, not estimates.
object LaghuText {
    fun layout(paint: Paint, text: String, maxWidthPx: Float, wrap: Boolean,
               maxLines: Int, ellipsize: Int): List<String> {
        if (maxWidthPx <= 0f) return listOf(text)
        val mode = when (ellipsize) {
            1 -> TextUtils.TruncateAt.END
            2 -> TextUtils.TruncateAt.MIDDLE
            3 -> TextUtils.TruncateAt.START
            else -> null
        }
        if (!wrap) {
            val one = text.replace('\n', ' ')
            return listOf(if (mode != null)
                TextUtils.ellipsize(one, android.text.TextPaint(paint), maxWidthPx, mode).toString() else one)
        }
        val lines = ArrayList<String>()
        for (para in text.split('\n')) {
            var rest = para
            while (rest.isNotEmpty()) {
                if (paint.measureText(rest) <= maxWidthPx) { lines.add(rest); break }
                var count = paint.breakText(rest, true, maxWidthPx, null)
                if (count <= 0) count = 1
                var cut = count
                val space = rest.lastIndexOf(' ', count - 1)
                if (space > 0) cut = space
                lines.add(rest.substring(0, cut).trimEnd())
                rest = rest.substring(cut).trimStart()
            }
            if (para.isEmpty()) lines.add("")
        }
        if (lines.isEmpty()) lines.add("")
        if (maxLines > 0 && lines.size > maxLines) {
            val kept = ArrayList(lines.subList(0, maxLines))
            if (mode != null) {
                // Re-join the overflow into the last line, then
                // ellipsize it to the measured width.
                val tail = (kept[maxLines - 1] + " " +
                    lines.subList(maxLines, lines.size).joinToString(" ")).trim()
                kept[maxLines - 1] =
                    TextUtils.ellipsize(tail, android.text.TextPaint(paint), maxWidthPx, mode).toString()
            }
            return kept
        }
        return lines
    }
}

"#);
    out
}

/// Enum host vocabulary (0.30.2): generated constants + require()
/// so host glue cannot invent a variant string; unknown is loud.
pub(crate) fn gen_enums(gen: &Gen) -> String {
    if gen.enums.is_empty() { return String::new(); }
    let mut out = String::from("// Enum vocabulary (0.30.2): variant names are generated, never hand-typed.\nobject LaghuEnums {\n");
    for (name, variants) in &gen.enums {
        let _ = writeln!(out, "    object {} {{", name);
        for v in variants { let _ = writeln!(out, "        const val {} = \"{}\"", v, v); }
        let _ = writeln!(out, "        val values = listOf({})", variants.join(", "));
        let _ = writeln!(out, "        fun require(v: String): String {{ require(v in values) {{ \"unknown {} variant: \" + v + \" (expected \" + values + \")\" }}; return v }}", name);
        out.push_str("    }\n");
    }
    out.push_str("}\n\n"); out
}

/// Typed seam record data classes (0.30.0): records used as facade
/// parameters/results or event payloads get a generated Kotlin data
/// class with the declared field names/types, so host glue speaks
/// typed values, not scaled-int lines or bare command strings.
pub(crate) fn gen_typed_records(gen: &Gen) -> String {
    let mut names: Vec<String> = Vec::new();
    let push = |n: &str, names: &mut Vec<String>| {
        if gen.record_fields(n).is_some() && !names.iter().any(|x| x == n) {
            names.push(n.to_string());
        }
    };
    for (_, params, ret, _, _, _, _) in &gen.facades {
        for prm in params { push(&prm.ty.name, &mut names); }
        if let Some(r) = ret { push(&r.name, &mut names); }
    }
    for (_, ty, _) in &gen.events { push(&ty.name, &mut names); }
    if names.is_empty() { return String::new(); }
    let mut out = String::new();
    out.push_str("// Typed seam records (0.30.0): generated data classes for\n// facade/event record payloads; fields in declared order.\n");
    for name in &names {
        let fields = gen.record_fields(name).cloned().unwrap_or_default();
        let parts: Vec<String> = fields.iter()
            .map(|f| format!("val {}: {}", f.name, kotlin_type(cat_of_type(&f.ty))))
            .collect();
        let _ = writeln!(out, "data class {}({})", name, parts.join(", "));
    }
    out.push('\n');
    out
}

/// Generic event-into-state host slot (0.30.0): glue calls
/// LaghuEvents.emit<Name>(typed values) from any thread; the emit
/// lands on the UI thread, writes the checked state field(s), and
/// persist+refresh runs exactly once. Zero idle: no timer, no
/// polling, no frames until an event arrives. No live activity:
/// emit returns false and the event is dropped (labelled ceiling;
/// producers re-emit current state on attach).
pub(crate) fn gen_events_object(gen: &Gen) -> String {
    let mut out = String::new();
    out.push_str("// Event-into-state (0.30.0): push-only typed events, zero idle.\n");
    out.push_str("object LaghuEvents {\n");
    out.push_str("    @Volatile private var activityRef: java.lang.ref.WeakReference<MainActivity>? = null\n");
    out.push_str("    fun attach(activity: MainActivity) { activityRef = java.lang.ref.WeakReference(activity) }\n");
    out.push_str("    fun detach(activity: MainActivity) { if (activityRef?.get() === activity) activityRef = null }\n");
    for (name, ty, _into) in &gen.events {
        let cap = cap_first(name);
        if let Some(rfs) = gen.record_fields(&ty.name) {
            let params: Vec<String> = rfs.iter()
                .map(|f| format!("{}: {}", f.name, kotlin_type(cat_of_type(&f.ty)))).collect();
            let args: Vec<String> = rfs.iter().map(|f| f.name.clone()).collect();
            let _ = writeln!(out, "    fun emit{}({}): Boolean {{", cap, params.join(", "));
            let _ = writeln!(out, "        val a = activityRef?.get() ?: return false");
            let _ = writeln!(out, "        a.runOnUiThread {{ a.emit{}({}) }}", cap, args.join(", "));
            out.push_str("        return true\n    }\n");
            let _ = writeln!(out, "    fun emit{}(event: {}): Boolean = emit{}({})",
                cap, ty.name, cap,
                rfs.iter().map(|f| format!("event.{}", f.name)).collect::<Vec<_>>().join(", "));
        } else {
            let _ = writeln!(out, "    fun emit{}(value: {}): Boolean {{",
                cap, kotlin_type(cat_of_type(ty)));
            out.push_str("        val a = activityRef?.get() ?: return false\n");
            let _ = writeln!(out, "        a.runOnUiThread {{ a.emit{}(value) }}", cap);
            out.push_str("        return true\n    }\n");
        }
    }
    out.push_str("}\n\n");
    out
}

/// MainActivity event delivery methods: write checked field(s),
/// persist before refresh (payload in state before processing).
pub(crate) fn gen_event_methods(gen: &Gen) -> String {
    let mut out = String::new();
    out.push_str("    // Event-into-state delivery (0.30.0): one persist+refresh\n    // per emitted event; nothing runs while idle.\n");
    for (name, ty, into) in &gen.events {
        let cap = cap_first(name);
        if let Some(rfs) = gen.record_fields(&ty.name) {
            let params: Vec<String> = rfs.iter()
                .map(|f| format!("{}: {}", f.name, kotlin_type(cat_of_type(&f.ty)))).collect();
            let _ = writeln!(out, "    fun emit{}({}) {{", cap, params.join(", "));
            for f in rfs {
                let _ = writeln!(out, "        nativeSet{}{}({})",
                    cap_first(into), cap_first(&f.name), f.name);
            }
        } else {
            let _ = writeln!(out, "    fun emit{}(value: {}) {{",
                cap, kotlin_type(cat_of_type(ty)));
            let _ = writeln!(out, "        nativeSet{}(value)", cap_first(into));
        }
        out.push_str("        persist(); refresh()\n    }\n");
    }
    out
}
