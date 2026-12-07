import '../api_client.dart';

import 'package:flutter/material.dart';

final RegExp emailRe = RegExp(r'^[^\s@]+@[^\s@]+\.[^\s@]+$');

enum RegisterStatus { idle, submitting, success, error }

class RegisterPayload {
  final String email;
  final String password;

  const RegisterPayload({required this.email, required this.password});
}

class RegisterPage extends StatefulWidget {
  final Future<void> Function(RegisterPayload payload)? onSubmit;

  const RegisterPage({super.key, this.onSubmit});

  @override
  State<RegisterPage> createState() => _RegisterPageState();
}

class _RegisterPageState extends State<RegisterPage> {
  final _emailCtrl = TextEditingController();
  final _passwordCtrl = TextEditingController();
  final _confirmCtrl = TextEditingController();
  final _serverCtrl = TextEditingController(text: ApiClient.instance.serverUrl);

  final _emailFocus = FocusNode();
  final _passwordFocus = FocusNode();
  final _confirmFocus = FocusNode();

  bool _showPassword = false;
  bool _emailTouched = false;
  bool _passwordTouched = false;
  bool _confirmTouched = false;

  RegisterStatus _status = RegisterStatus.idle;
  String _errorMessage = '';

  @override
  void initState() {
    super.initState();
    _emailFocus.addListener(() {
      if (!_emailFocus.hasFocus) setState(() => _emailTouched = true);
    });
    _passwordFocus.addListener(() {
      if (!_passwordFocus.hasFocus) setState(() => _passwordTouched = true);
    });
    _confirmFocus.addListener(() {
      if (!_confirmFocus.hasFocus) setState(() => _confirmTouched = true);
    });
  }

  @override
  void dispose() {
    _emailCtrl.dispose();
    _passwordCtrl.dispose();
    _confirmCtrl.dispose();
    _emailFocus.dispose();
    _passwordFocus.dispose();
    _confirmFocus.dispose();
    _serverCtrl.dispose();
    super.dispose();
  }

  String? get _emailError => _emailTouched && !emailRe.hasMatch(_emailCtrl.text)
      ? 'Enter a valid email address'
      : null;

  String? get _passwordError => _passwordTouched && _passwordCtrl.text.isEmpty
      ? 'Password is required'
      : null;

  String? get _confirmError {
    if (!_confirmTouched) return null;
    if (_confirmCtrl.text.isEmpty) return 'Please confirm your password';
    if (_confirmCtrl.text != _passwordCtrl.text)
      return 'Passwords do not match';
    return null;
  }

  bool get _canSubmit =>
      _serverValid &&
      emailRe.hasMatch(_emailCtrl.text) &&
      _passwordCtrl.text.isNotEmpty &&
      _confirmCtrl.text == _passwordCtrl.text &&
      _status != RegisterStatus.submitting;

  bool get _serverValid {
    final s = _serverCtrl.text.trim();
    if (s.isEmpty) return false;
    final u = Uri.tryParse(s.contains('://') ? s : 'http://$s');
    return u != null && u.host.isNotEmpty;
  }

  String? get _serverError => _serverCtrl.text.isNotEmpty && !_serverValid
      ? 'Enter a valid address (e.g. 192.168.1.20:8080)'
      : null;

  Future<void> _fetchRegister() async {
    ApiClient.instance.setServer(_serverCtrl.text);
    await ApiClient.instance.register(_emailCtrl.text, _passwordCtrl.text);
    if (!mounted) return;
    setState(() => _status = RegisterStatus.success);
    await Future.delayed(const Duration(milliseconds: 800));
    if (!mounted) return;
    Navigator.of(context).pushReplacementNamed('/login');
  }

  Future<void> _handleSubmit() async {
    setState(() {
      _emailTouched = true;
      _passwordTouched = true;
      _confirmTouched = true;
    });
    if (!emailRe.hasMatch(_emailCtrl.text) ||
        _passwordCtrl.text.isEmpty ||
        _confirmCtrl.text != _passwordCtrl.text) {
      return;
    }
    if (!_serverValid ||
        !emailRe.hasMatch(_emailCtrl.text) ||
        _passwordCtrl.text.isEmpty ||
        _confirmCtrl.text != _passwordCtrl.text) {
      return;
    }
    setState(() {
      _status = RegisterStatus.submitting;
      _errorMessage = '';
      if (!_serverValid ||
          !emailRe.hasMatch(_emailCtrl.text) ||
          _passwordCtrl.text.isEmpty ||
          _confirmCtrl.text != _passwordCtrl.text) {
        return;
      }
    });

    try {
      final onSubmit = widget.onSubmit;
      if (onSubmit != null) {
        await onSubmit(
          RegisterPayload(email: _emailCtrl.text, password: _passwordCtrl.text),
        );
        if (!mounted) return;
        setState(() => _status = RegisterStatus.success);
      } else {
        await _fetchRegister();
      }
    } on ApiException catch (e) {
      if (!mounted) return;
      setState(() {
        _status = RegisterStatus.error;
        _errorMessage = e.message;
      });
    } catch (err) {
      debugPrint('$err');
      if (!mounted) return;
      setState(() {
        _status = RegisterStatus.error;
        _errorMessage = "Couldn't reach the server. Try again later.";
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    return Scaffold(
      body: LayoutBuilder(
        builder: (context, constraints) {
          final wide = constraints.maxWidth >= 800;
          return Row(
            children: [
              if (wide) const Expanded(child: _BriefPanel()),
              Expanded(child: _buildFormPanel(context)),
            ],
          );
        },
      ),
    );
  }

  Widget _buildFormPanel(BuildContext context) {
    final theme = Theme.of(context);

    return SafeArea(
      child: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text('Register', style: theme.textTheme.headlineMedium),
                const SizedBox(height: 16),

                if (_status == RegisterStatus.error)
                  _Banner(message: _errorMessage, isError: true),
                if (_status == RegisterStatus.success)
                  const _Banner(
                    message:
                        'Registration successful. Redirecting to login page…',
                    isError: false,
                  ),

                // Server address
                TextField(
                  controller: _serverCtrl,
                  keyboardType: TextInputType.url,
                  autocorrect: false,
                  textInputAction: TextInputAction.next,
                  onChanged: (_) => setState(() {}),
                  decoration: InputDecoration(
                    labelText: 'Server address',
                    hintText: '192.168.1.20:8080',
                    helperText: 'IP of the computer running the backend',
                    errorText: _serverError,
                    border: const OutlineInputBorder(),
                  ),
                ),

                const SizedBox(height: 16),

                // Email
                TextField(
                  controller: _emailCtrl,
                  focusNode: _emailFocus,
                  autofocus: true,
                  keyboardType: TextInputType.emailAddress,
                  autofillHints: const [AutofillHints.email],
                  textInputAction: TextInputAction.next,
                  onChanged: (_) => setState(() {}),
                  decoration: InputDecoration(
                    labelText: 'Email',
                    hintText: 'you@company.com',
                    errorText: _emailError,
                    border: const OutlineInputBorder(),
                  ),
                ),

                Align(
                  alignment: Alignment.centerLeft,
                  child: TextButton(
                    onPressed: () =>
                        Navigator.of(context).pushReplacementNamed('/login'),
                    child: const Text('Already have an account? Sign in'),
                  ),
                ),

                // Password
                TextField(
                  controller: _passwordCtrl,
                  focusNode: _passwordFocus,
                  obscureText: !_showPassword,
                  autofillHints: const [AutofillHints.newPassword],
                  textInputAction: TextInputAction.next,
                  onChanged: (_) => setState(() {}),
                  decoration: InputDecoration(
                    labelText: 'Password',
                    hintText: '••••••••',
                    errorText: _passwordError,
                    border: const OutlineInputBorder(),
                    suffixIcon: TextButton(
                      onPressed: () =>
                          setState(() => _showPassword = !_showPassword),
                      child: Text(_showPassword ? 'Hide' : 'Show'),
                    ),
                  ),
                ),
                const SizedBox(height: 16),

                // Confirm password
                TextField(
                  controller: _confirmCtrl,
                  focusNode: _confirmFocus,
                  obscureText: !_showPassword,
                  autofillHints: const [AutofillHints.newPassword],
                  textInputAction: TextInputAction.done,
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) {
                    if (_canSubmit) _handleSubmit();
                  },
                  decoration: InputDecoration(
                    labelText: 'Confirm Password',
                    hintText: '••••••••',
                    errorText: _confirmTouched ? _confirmError : null,
                    border: const OutlineInputBorder(),
                  ),
                ),
                const SizedBox(height: 24),

                FilledButton(
                  onPressed: _canSubmit ? _handleSubmit : null,
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: 14),
                    child: Text(
                      _status == RegisterStatus.submitting
                          ? 'Registering…'
                          : 'Register',
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Panneau latéral (équivalent de <aside className="mrd-brief">).
class _BriefPanel extends StatelessWidget {
  const _BriefPanel();

  @override
  Widget build(BuildContext context) {
    return Container(
      color: const Color(0xFF111827),
      alignment: Alignment.center,
      child: const Text(
        'AREHAJ',
        style: TextStyle(
          color: Colors.white,
          fontSize: 32,
          fontWeight: FontWeight.bold,
          letterSpacing: 4,
        ),
      ),
    );
  }
}

/// Bannière d'erreur / succès.
class _Banner extends StatelessWidget {
  final String message;
  final bool isError;

  const _Banner({required this.message, required this.isError});

  @override
  Widget build(BuildContext context) {
    final color = isError ? Colors.red : Colors.green;
    return Container(
      margin: const EdgeInsets.only(bottom: 16),
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.1),
        border: Border.all(color: color),
        borderRadius: BorderRadius.circular(8),
      ),
      child: Semantics(
        liveRegion: true,
        child: Text(message, style: TextStyle(color: color.shade800)),
      ),
    );
  }
}
